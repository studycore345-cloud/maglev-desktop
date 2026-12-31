//! Video-site downloads.
//!
//! Finding formats and downloading them is delegated to the bundled `yt-dlp.exe` (plus `ffmpeg.exe`
//! for merging separate video/audio streams and converting audio). Maglev runs the tools as child
//! processes with hidden consoles, reads their line-based progress output, and keeps all queueing,
//! pausing and UI state in Rust.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::download::RunOutcome;
use crate::engine::Engine;
use crate::models::{format_size, sanitize_filename, TaskStatus, VideoInfo, VideoQuality};
use crate::store::{find_tool, tool_dir};

pub fn yt_dlp_path() -> Result<PathBuf, String> {
    find_tool("yt-dlp").ok_or_else(|| "yt-dlp.exe is missing. Reinstall Maglev or place yt-dlp.exe in the resources\\bin folder next to the app.".to_string())
}

pub fn ffmpeg_dir() -> Option<PathBuf> {
    tool_dir("ffmpeg")
}

pub fn ffmpeg_available() -> bool {
    ffmpeg_dir().is_some()
}

fn hidden_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn add_ffmpeg_args(cmd: &mut Command) {
    if let Some(dir) = ffmpeg_dir() {
        cmd.arg("--ffmpeg-location").arg(dir);
    }
}

fn no_js_runtime_needed() {}

#[derive(Debug, Deserialize)]
struct RawFormat {
    #[serde(default)]
    format_id: String,
    #[serde(default)]
    format_note: Option<String>,
    #[serde(default)]
    ext: Option<String>,
    #[serde(default)]
    protocol: Option<String>,
    #[serde(default)]
    vcodec: Option<String>,
    #[serde(default)]
    acodec: Option<String>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    fps: Option<f64>,
    #[serde(default)]
    filesize: Option<u64>,
    #[serde(default)]
    filesize_approx: Option<u64>,
    #[serde(default)]
    tbr: Option<f64>,
    #[serde(default)]
    abr: Option<f64>,
    #[serde(default)]
    vbr: Option<f64>,
}

impl RawFormat {
    fn size(&self) -> Option<u64> {
        self.filesize.or(self.filesize_approx)
    }
    fn is_video(&self) -> bool {
        let vc = self.vcodec.as_deref().unwrap_or("none");
        vc != "none" && self.height.unwrap_or(0) > 0
    }
    fn is_audio(&self) -> bool {
        let ac = self.acodec.as_deref().unwrap_or("none");
        ac != "none"
    }
    fn is_storyboardish(&self) -> bool {
        let proto = self.protocol.as_deref().unwrap_or("");
        let note = self.format_note.as_deref().unwrap_or("");
        proto == "mhtml" || note.contains("storyboard") || note.contains("Storyboard")
    }
}

#[derive(Debug, Deserialize)]
struct RawInfo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    fulltitle: Option<String>,
    #[serde(default)]
    uploader: Option<String>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    thumbnail: Option<String>,
    #[serde(default)]
    extractor_key: Option<String>,
    #[serde(default)]
    extractor: Option<String>,
    #[serde(default)]
    webpage_url: Option<String>,
    #[serde(default)]
    formats: Vec<RawFormat>,
}

/// Resolve a page URL to a title and a list of quality options (including audio-only choices).
pub async fn resolve_video(url: &str) -> Result<VideoInfo, String> {
    let yt = yt_dlp_path()?;
    let mut cmd = hidden_command(&yt);
    cmd.args([
        "--dump-single-json",
        "--no-playlist",
        "--no-warnings",
        "--skip-download",
        "--socket-timeout",
        "20",
        "--retries",
        "2",
    ]);
    cmd.arg(url);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());

    let child = cmd.spawn().map_err(|e| format!("Could not start yt-dlp: {e}"))?;
    let output = tokio::time::timeout(Duration::from_secs(75), child.wait_with_output())
        .await
        .map_err(|_| "Finding the video timed out. Check your connection and try again.".to_string())?
        .map_err(|e| format!("yt-dlp failed: {e}"))?;

    if !output.status.success() {
        return Err(friendly_yt_error(&String::from_utf8_lossy(&output.stderr)));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    // yt-dlp sometimes prints warnings before the JSON; the object starts on the first '{' line.
    let json_text = match stdout.find('{') {
        Some(idx) => &stdout[idx..],
        None => return Err("yt-dlp did not return any video information for this link.".to_string()),
    };
    let raw: RawInfo = serde_json::from_str(json_text.trim()).map_err(|e| format!("Could not read the video information: {e}"))?;
    let title = raw
        .title
        .or(raw.fulltitle)
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| crate::models::title_from_url(url));
    let uploader = raw.uploader.or(raw.channel).unwrap_or_default();
    let extractor = raw.extractor_key.or(raw.extractor).unwrap_or_else(|| "Video".to_string());
    let duration_secs = raw.duration.filter(|d| *d > 0.0).map(|d| d.round() as u64);
    let webpage_url = raw.webpage_url.filter(|u| !u.trim().is_empty()).unwrap_or_else(|| url.to_string());

    let qualities = build_qualities(&raw.formats, duration_secs);

    Ok(VideoInfo {
        url: url.to_string(),
        title,
        uploader,
        duration_secs,
        thumbnail: raw.thumbnail,
        extractor,
        qualities,
        webpage_url,
    })
}

fn parse_number(value: &str) -> Option<f64> {
    let v = value.trim();
    if v.is_empty() || v.eq_ignore_ascii_case("NA") || v.eq_ignore_ascii_case("None") || v.eq_ignore_ascii_case("N/A") {
        return None;
    }
    v.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn build_qualities(formats: &[RawFormat], duration_secs: Option<u64>) -> Vec<VideoQuality> {
    let usable: Vec<&RawFormat> = formats.iter().filter(|f| !f.is_storyboardish()).collect();

    // Best audio format by bitrate.
    let best_audio = usable
        .iter()
        .filter(|f| f.is_audio() && !f.is_video())
        .max_by(|a, b| {
            let ka = a.abr.or(a.tbr).unwrap_or(0.0);
            let kb = b.abr.or(b.tbr).unwrap_or(0.0);
            ka.partial_cmp(&kb).unwrap_or(std::cmp::Ordering::Equal)
        })
        .copied();
    let audio_size = best_audio.and_then(|a| a.size());
    let audio_bitrate = best_audio.and_then(|a| a.abr.or(a.tbr)).unwrap_or(128.0);

    // Best video format per height.
    let mut per_height: BTreeMap<u32, &RawFormat> = BTreeMap::new();
    for f in usable.iter().copied().filter(|f| f.is_video()) {
        let h = f.height.unwrap_or(0);
        if h < 144 {
            continue;
        }
        let score = |x: &RawFormat| -> f64 {
            let br = x.tbr.or(x.vbr).unwrap_or(0.0);
            // Prefer mp4 (plays everywhere) when bitrates are similar.
            let ext_bonus = if x.ext.as_deref() == Some("mp4") { 0.05 } else { 0.0 };
            br * (1.0 + ext_bonus)
        };
        match per_height.get(&h) {
            Some(existing) if score(existing) >= score(f) => {}
            _ => {
                per_height.insert(h, f);
            }
        }
    }

    let mut heights: Vec<(u32, &RawFormat)> = per_height.into_iter().collect();
    heights.sort_by(|a, b| b.0.cmp(&a.0));
    let max_height = heights.first().map(|h| h.0).unwrap_or(0);
    let max_height_count = heights.len();

    let mut out: Vec<VideoQuality> = Vec::new();
    for (idx, (h, fmt)) in heights.iter().enumerate() {
        let label = format!("{h}p");
        let badge = if *h >= 2160 {
            Some("4K".to_string())
        } else if *h >= 1440 {
            Some("2K".to_string())
        } else if *h >= 1080 {
            Some("Full HD".to_string())
        } else if idx == 0 && max_height_count > 1 {
            Some("Best".to_string())
        } else {
            None
        };
        let mut note_parts: Vec<String> = Vec::new();
        if let Some(fps) = fmt.fps.filter(|f| *f >= 45.0) {
            note_parts.push(format!("{} fps", fps.round() as u32));
        }
        let ext = fmt.ext.as_deref().unwrap_or("mp4").to_ascii_uppercase();
        note_parts.push(ext);
        let mut bytes = fmt.size().or_else(|| {
            let kbps = fmt.tbr.or(fmt.vbr).unwrap_or(0.0);
            let dur = duration_secs? as f64;
            if kbps > 0.0 { Some((kbps * 1000.0 / 8.0 * dur) as u64) } else { None }
        });
        let mut merged_known = bytes.is_some();
        if let Some(b) = bytes {
            bytes = Some(b + audio_size.unwrap_or(0));
        } else if let Some(dur) = duration_secs {
            let kbps = fmt.tbr.or(fmt.vbr).unwrap_or(0.0);
            if kbps > 0.0 {
                let vbytes = (kbps * 1000.0 / 8.0 * dur as f64) as u64;
                bytes = Some(vbytes + audio_size.unwrap_or(0));
                merged_known = true;
            }
        }
        let _ = merged_known;
        if let Some(b) = bytes {
            note_parts.push(format!("~{}", format_size(b)));
        }
        // yt-dlp merges separate video+audio streams; say so on the top quality.
        if idx == 0 || *h == max_height {
            note_parts.push("video + audio".to_string());
        }
        let selector = format!("bestvideo[height<={h}]+bestaudio/best[height<={h}]/best");
        out.push(VideoQuality {
            id: format!("video-{h}"),
            label,
            note: note_parts.join(" · "),
            badge,
            selector,
            estimated_bytes: bytes,
            audio_only: false,
            audio_format: None,
        });
    }

    // Audio choices.
    let approx_audio = duration_secs.and_then(|d| {
        if audio_bitrate > 0.0 {
            Some((audio_bitrate * 1000.0 / 8.0 * d as f64) as u64)
        } else {
            None
        }
    });
    if ffmpeg_available() {
        out.push(VideoQuality {
            id: "audio-mp3".to_string(),
            label: "Audio · MP3".to_string(),
            note: format!("Best audio converted to MP3{}", approx_audio.map(|b| format!(" · ~{}", format_size(b))).unwrap_or_default()),
            badge: Some("Music".to_string()),
            selector: "bestaudio/best".to_string(),
            estimated_bytes: approx_audio,
            audio_only: true,
            audio_format: Some("mp3".to_string()),
        });
    }
    out.push(VideoQuality {
        id: "audio-m4a".to_string(),
        label: "Audio · M4A".to_string(),
        note: format!("Best audio kept as M4A{}", approx_audio.map(|b| format!(" · ~{}", format_size(b))).unwrap_or_default()),
        badge: None,
        selector: "bestaudio[ext=m4a]/bestaudio/best".to_string(),
        estimated_bytes: approx_audio,
        audio_only: true,
        audio_format: Some("m4a".to_string()),
    });

    if out.is_empty() {
        out.push(VideoQuality {
            id: "video-best".to_string(),
            label: "Best quality".to_string(),
            note: "Video + audio".to_string(),
            badge: Some("Best".to_string()),
            selector: "bestvideo+bestaudio/best".to_string(),
            estimated_bytes: None,
            audio_only: false,
            audio_format: None,
        });
    }
    out
}

fn friendly_yt_error(raw: &str) -> String {
    let lines: Vec<&str> = raw.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    let joined = lines.join("\n");
    let lower = joined.to_ascii_lowercase();
    if lower.contains("unsupported url") {
        return "This site isn't supported by the video extractor. If it links straight to a media file, try saving it as a web file.".to_string();
    }
    if lower.contains("sign in to confirm") || lower.contains("not a bot") {
        return "The site asked for a sign-in check (bot verification). Open the link in the built-in browser and try Save this video from there, or try again later.".to_string();
    }
    if lower.contains("video unavailable") || lower.contains("private video") || lower.contains("has been removed") {
        return "This video is unavailable (it may be private, removed, or blocked in your region).".to_string();
    }
    if lower.contains("age") && lower.contains("confirm") {
        return "This video is age-restricted and the site requires a signed-in account.".to_string();
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "The site took too long to respond. Check your connection and try again.".to_string();
    }
    // Pick the last ERROR line without the noisy prefix.
    if let Some(err_line) = lines.iter().rev().find(|l| l.to_ascii_uppercase().starts_with("ERROR:")) {
        let msg = err_line[6..].trim();
        return truncate(msg, 280);
    }
    let tail: Vec<&str> = lines.iter().rev().take(3).rev().copied().collect();
    if tail.is_empty() {
        "The video extractor failed without saying why.".to_string()
    } else {
        truncate(&tail.join(" · "), 280)
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push('…');
        out
    }
}

fn parse_progress(line: &str) -> Option<(Option<u64>, Option<u64>, Option<u64>, Option<u64>)> {
    let rest = line.strip_prefix("MGPROGRESS ")?;
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let downloaded = parse_number(parts[0]).map(|v| v.max(0.0) as u64);
    let total_bytes = parse_number(parts[1]).map(|v| v.max(0.0) as u64).filter(|v| *v > 0);
    let total_est = parse_number(parts[2]).map(|v| v.max(0.0) as u64).filter(|v| *v > 0);
    let speed = parse_number(parts[3]).map(|v| v.max(0.0) as u64);
    let eta = parse_number(parts[4]).map(|v| v.max(0.0) as u64);
    Some((downloaded, total_bytes.or(total_est), speed, eta))
}

/// Download one video job using yt-dlp. Returns the final file path on success.
pub async fn run(engine: Arc<Engine>, id: String, cancel: Arc<AtomicBool>) -> RunOutcome {
    let Some(item) = engine.item(&id) else {
        return RunOutcome::Failed("This download no longer exists.".to_string());
    };
    let save_dir = if item.save_dir.trim().is_empty() { engine.download_dir() } else { item.save_dir.clone() };
    if let Err(e) = std::fs::create_dir_all(&save_dir) {
        return RunOutcome::Failed(format!("Could not create the download folder: {e}"));
    }
    let selector = item
        .format_selector
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| if item.audio_only { "bestaudio/best".to_string() } else { "bestvideo+bestaudio/best".to_string() });

    let first = attempt(&engine, &id, &item.url, &selector, &save_dir, item.audio_only, item.audio_format.as_deref(), &cancel, &item.title).await;
    let result = match first {
        Attempt::FormatUnavailable => {
            // Retry once with a forgiving selector for sites whose formats don't map onto heights.
            let relaxed = if item.audio_only {
                "bestaudio/best".to_string()
            } else {
                let h = selector
                    .split("height<=")
                    .nth(1)
                    .and_then(|s| s.split(']').next())
                    .and_then(|s| s.parse::<u32>().ok());
                match h {
                    Some(h) => format!("best[height<={h}]/best"),
                    None => "best".to_string(),
                }
            };
            match attempt(&engine, &id, &item.url, &relaxed, &save_dir, item.audio_only, item.audio_format.as_deref(), &cancel, &item.title).await {
                Attempt::Done(p) => Attempt::Done(p),
                Attempt::Failed(e) => Attempt::Failed(e),
                Attempt::FormatUnavailable => Attempt::Failed("No downloadable format matched the chosen quality. Pick another quality and try again.".to_string()),
            }
        }
        other => other,
    };

    match result {
        Attempt::Done(path) => {
            let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            engine.update_item(&id, |d| {
                d.status = TaskStatus::Done;
                d.progress = Some(1.0);
                d.speed_bps = 0;
                d.eta_secs = Some(0);
                d.stage = None;
                d.error = None;
                d.output_path = Some(path.to_string_lossy().into_owned());
                d.filename = filename.clone();
                if d.total == 0 {
                    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                    d.total = bytes;
                    d.downloaded = bytes;
                } else {
                    d.downloaded = d.total;
                }
                d.completed_at = Some(crate::models::now_secs());
                d.auto_resume = false;
            });
            RunOutcome::Done
        }
        Attempt::Failed(e) => {
            if cancel.load(Ordering::Relaxed) {
                RunOutcome::Paused
            } else {
                RunOutcome::Failed(e)
            }
        }
        Attempt::FormatUnavailable => RunOutcome::Failed("No downloadable format matched the chosen quality.".to_string()),
    }
}

enum Attempt {
    Done(PathBuf),
    Failed(String),
    FormatUnavailable,
}

#[allow(clippy::too_many_arguments)]
async fn attempt(
    engine: &Arc<Engine>,
    id: &str,
    url: &str,
    selector: &str,
    save_dir: &str,
    audio_only: bool,
    audio_format: Option<&str>,
    cancel: &Arc<AtomicBool>,
    title: &str,
) -> Attempt {
    let yt = match yt_dlp_path() {
        Ok(p) => p,
        Err(e) => return Attempt::Failed(e),
    };
    engine.update_item(id, |d| {
        d.status = TaskStatus::Downloading;
        d.stage = Some("Starting yt-dlp".to_string());
        d.error = None;
        d.speed_bps = 0;
    });

    let mut cmd = hidden_command(&yt);
    cmd.arg("--newline")
        .arg("--progress")
        .arg("--no-playlist")
        .arg("--no-warnings")
        .arg("--windows-filenames")
        .arg("--continue")
        .arg("--socket-timeout")
        .arg("20")
        .arg("--retries")
        .arg("5")
        .arg("--fragment-retries")
        .arg("5")
        .arg("--progress-template")
        .arg("download:MGPROGRESS %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s")
        .arg("--print")
        .arg("after_move:MGFINAL %(filepath)s")
        .arg("-f")
        .arg(selector)
        .arg("-P")
        .arg(save_dir)
        .arg("-o")
        .arg("%(title).170B [%(id)s].%(ext)s");
    add_ffmpeg_args(&mut cmd);
    if audio_only {
        let fmt = audio_format.unwrap_or("mp3");
        cmd.arg("-x").arg("--audio-format").arg(fmt);
        if fmt == "mp3" {
            cmd.arg("--audio-quality").arg("0");
        }
    } else {
        cmd.arg("--merge-output-format").arg("mp4");
    }
    cmd.arg("--").arg(url);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Attempt::Failed(format!("Could not start yt-dlp: {e}")),
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

    if let Some(out) = stdout {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx.send(line);
            }
        });
    }
    if let Some(err) = stderr {
        let tx = tx.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = tx.send(line);
            }
        });
    }
    drop(tx);

    let mut final_path: Option<PathBuf> = None;
    let mut tail: Vec<String> = Vec::new();
    let mut saw_format_unavailable = false;
    let mut paused = false;
    let mut ticker = tokio::time::interval(Duration::from_millis(400));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = ticker.tick() => {
                if cancel.load(Ordering::Relaxed) {
                    paused = true;
                    let _ = child.kill().await;
                    break;
                }
            }
            line = rx.recv() => {
                let Some(line) = line else { break; };
                let line = line.trim().to_string();
                if line.is_empty() {
                    continue;
                }
                if let Some((downloaded, total, speed, eta)) = parse_progress(&line) {
                    if let Some(dl) = downloaded {
                        engine.update_item(id, |d| {
                            d.status = TaskStatus::Downloading;
                            d.stage = Some("Downloading".to_string());
                            d.downloaded = dl;
                            if let Some(t) = total { d.total = t; }
                            d.progress = if d.total > 0 { Some((dl as f64 / d.total as f64).clamp(0.0, 1.0) as f32) } else { None };
                            d.speed_bps = speed.unwrap_or(0);
                            d.eta_secs = eta;
                            d.connections = 1;
                        });
                    }
                    continue;
                }
                if let Some(path) = line.strip_prefix("MGFINAL ") {
                    let p = PathBuf::from(path.trim());
                    if !p.as_os_str().is_empty() {
                        final_path = Some(p);
                    }
                    continue;
                }
                let lower = line.to_ascii_lowercase();
                if lower.contains("requested format is not available") || lower.contains("requested merging of multiple formats") {
                    saw_format_unavailable = true;
                }
                if line.starts_with("[Merger]") || lower.contains("merging formats") || lower.contains("fixup") {
                    engine.update_item(id, |d| {
                        d.stage = Some("Merging video and audio".to_string());
                        d.speed_bps = 0;
                        d.eta_secs = None;
                    });
                } else if line.starts_with("[ExtractAudio]") || lower.contains("destination:") && audio_only {
                    engine.update_item(id, |d| {
                        d.stage = Some("Converting audio".to_string());
                        d.speed_bps = 0;
                        d.eta_secs = None;
                    });
                    if let Some((_, dest)) = line.rsplit_once("Destination: ") {
                        final_path = Some(PathBuf::from(dest.trim()));
                    }
                } else if line.starts_with("[download] Destination: ") {
                    if audio_only {
                        // Will be replaced by the converted path.
                    }
                }
                tail.push(line);
                if tail.len() > 14 {
                    tail.remove(0);
                }
            }
        }
    }

    let status = match tokio::time::timeout(Duration::from_secs(10), child.wait()).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => return Attempt::Failed(format!("yt-dlp could not be waited on: {e}")),
        Err(_) => {
            let _ = child.kill().await;
            if paused { return Attempt::Failed("paused".to_string()); }
            return Attempt::Failed("yt-dlp did not exit after finishing.".to_string());
        }
    };

    if paused || cancel.load(Ordering::Relaxed) {
        return Attempt::Failed("paused".to_string());
    }
    if status.success() {
        let mut path = final_path;
        if let Some(p) = &path {
            if !p.exists() {
                path = None;
            }
        }
        let Some(path) = path.or_else(|| newest_output(save_dir, title)) else {
            return Attempt::Failed("yt-dlp reported success but the finished file could not be found.".to_string());
        };
        return Attempt::Done(path);
    }
    if saw_format_unavailable {
        return Attempt::FormatUnavailable;
    }
    let error_text = tail.join("\n");
    Attempt::Failed(friendly_yt_error(&error_text))
}

/// Find the newest finished media file in the save folder (used when yt-dlp didn't print a path).
fn newest_output(save_dir: &str, title: &str) -> Option<PathBuf> {
    let dir = Path::new(save_dir);
    let entries = std::fs::read_dir(dir).ok()?;
    let title_key: String = sanitize_filename(title, "").chars().take(24).collect::<String>().to_ascii_lowercase();
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi" | "mp3" | "m4a" | "opus" | "ogg" | "flac" | "wav") {
            continue;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        let recent = modified.elapsed().map(|d| d.as_secs() < 600).unwrap_or(false);
        if !recent {
            continue;
        }
        let title_match = !title_key.is_empty() && name.contains(&title_key);
        let score_time = if title_match { modified + Duration::from_secs(3600) } else { modified };
        if best.as_ref().map(|(t, _)| score_time > *t).unwrap_or(true) {
            best = Some((score_time, path));
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::format_duration;

    #[test]
    fn progress_lines_are_parsed() {
        let (dl, total, speed, eta) = parse_progress("MGPROGRESS 65478 NA 73641.0 72609.82 NA").unwrap();
        assert_eq!(dl, Some(65478));
        assert_eq!(total, Some(73641));
        assert_eq!(speed, Some(72609));
        assert_eq!(eta, None);
        let (dl, total, speed, eta) = parse_progress("MGPROGRESS 100 1000 NA 50 20").unwrap();
        assert_eq!((dl, total, speed, eta), (Some(100), Some(1000), Some(50), Some(20)));
        assert!(parse_progress("not progress").is_none());
    }

    #[test]
    fn qualities_are_built_from_formats() {
        let formats = vec![
            RawFormat { format_id: "137".into(), format_note: Some("1080p".into()), ext: Some("mp4".into()), protocol: Some("https".into()), vcodec: Some("avc1".into()), acodec: Some("none".into()), width: Some(1920), height: Some(1080), fps: Some(30.0), filesize: Some(50_000_000), filesize_approx: None, tbr: Some(4500.0), abr: None, vbr: None },
            RawFormat { format_id: "22".into(), format_note: Some("720p".into()), ext: Some("mp4".into()), protocol: Some("https".into()), vcodec: Some("avc1".into()), acodec: Some("mp4a".into()), width: Some(1280), height: Some(720), fps: Some(30.0), filesize: Some(20_000_000), filesize_approx: None, tbr: Some(1500.0), abr: None, vbr: None },
            RawFormat { format_id: "140".into(), format_note: None, ext: Some("m4a".into()), protocol: Some("https".into()), vcodec: Some("none".into()), acodec: Some("mp4a".into()), width: None, height: None, fps: None, filesize: None, filesize_approx: Some(3_000_000), tbr: None, abr: Some(129.0), vbr: None },
            RawFormat { format_id: "sb0".into(), format_note: Some("storyboard".into()), ext: Some("mhtml".into()), protocol: Some("mhtml".into()), vcodec: Some("none".into()), acodec: Some("none".into()), width: Some(160), height: Some(90), fps: None, filesize: None, filesize_approx: None, tbr: None, abr: None, vbr: None },
        ];
        let q = build_qualities(&formats, Some(100));
        assert!(q.iter().any(|x| x.label == "1080p"));
        assert!(q.iter().any(|x| x.label == "720p"));
        assert!(q.iter().any(|x| x.audio_only && x.audio_format.as_deref() == Some("m4a")));
        assert!(!q.iter().any(|x| x.label == "90p"));
        let best = q.iter().find(|x| x.label == "1080p").unwrap();
        assert!(best.note.contains("video + audio"));
        assert_eq!(best.estimated_bytes, Some(53_000_000));
    }

    #[test]
    fn friendly_errors_are_human() {
        assert!(friendly_yt_error("ERROR: Unsupported URL: https://example.com").contains("isn't supported"));
        assert!(friendly_yt_error("ERROR: [youtube] x: Video unavailable").contains("unavailable"));
        assert!(friendly_yt_error("ERROR: [youtube] x: Sign in to confirm you’re not a bot").contains("sign-in check"));
    }

    #[test]
    fn duration_formatting_is_compact() {
        assert_eq!(format_duration(Some(75)), "1:15");
        assert_eq!(format_duration(Some(3725)), "1:02:05");
    }
}
