//! Resumable HTTP downloads.
//!
//! A file is first probed with a one-byte ranged GET. If the server supports ranges and the
//! file is large enough, it is split into segments that are fetched in parallel and written
//! straight into a preallocated `.part` file. Segment progress is saved in a small JSON sidecar
//! so a paused or interrupted download continues where it stopped — including after a restart.

#![allow(dead_code)]

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use parking_lot::Mutex;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE, USER_AGENT};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::task::JoinSet;

use crate::download::RunOutcome;
use crate::engine::Engine;
use crate::models::{host_of, sanitize_filename, title_from_url, TaskStatus};
use crate::store::{parts_dir, unique_path};

const CHUNK: usize = 64 * 1024;
const MIN_MULTIPART: u64 = 1024 * 1024;
/// How long a connection may stay silent before the transfer is treated as stalled.
const STREAM_IDLE: Duration = Duration::from_secs(30);
/// How long to wait for the initial probe response.
const PROBE_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Segment {
    start: u64,
    end: u64,
    done: u64,
}

impl Segment {
    fn remaining(&self) -> u64 {
        (self.end - self.start + 1).saturating_sub(self.done)
    }
    fn complete(&self) -> bool {
        self.remaining() == 0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PartState {
    url: String,
    total: u64,
    segments: Vec<Segment>,
    ranges: bool,
}

struct Probe {
    final_url: String,
    total: u64,
    ranges: bool,
    filename: Option<String>,
    mime: Option<String>,
}

fn sidecar_path(id: &str) -> PathBuf {
    parts_dir().join(format!("{id}.json"))
}

fn part_path(id: &str) -> PathBuf {
    parts_dir().join(format!("{id}.part"))
}

fn clean_partials(id: &str) {
    let _ = fs::remove_file(sidecar_path(id));
    let _ = fs::remove_file(part_path(id));
}

pub fn discard_partials(id: &str) {
    clean_partials(id);
}

async fn probe(client: &Client, url: &str) -> Result<Probe, String> {
    let resp = match tokio::time::timeout(
        PROBE_TIMEOUT,
        client
            .get(url)
            .header(RANGE, "bytes=0-0")
            .header(ACCEPT_ENCODING, "identity")
            .send(),
    )
    .await
    {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return Err(format!("Could not reach the server: {}", friendly_reqwest_error(&e))),
        Err(_) => return Err("The server did not answer in time. Check your connection and try again.".to_string()),
    };

    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
        return Err("The server said this file does not exist (404).".to_string());
    }
    if status == StatusCode::FORBIDDEN || status == StatusCode::UNAUTHORIZED {
        return Err(format!("The server refused the request ({}). The link may have expired.", status.as_u16()));
    }
    if !status.is_success() {
        return Err(format!("The server answered with HTTP {}.", status.as_u16()));
    }

    let final_url = resp.url().to_string();
    let headers = resp.headers().clone();
    let mut total = 0u64;
    let mut ranges = false;

    if status == StatusCode::PARTIAL_CONTENT {
        ranges = true;
        if let Some(cr) = headers.get(CONTENT_RANGE).and_then(|v| v.to_str().ok()) {
            if let Some((_, total_part)) = cr.rsplit_once('/') {
                if let Ok(n) = total_part.trim().parse::<u64>() {
                    total = n;
                }
            }
        }
    } else if let Some(len) = headers.get(CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|s| s.trim().parse::<u64>().ok()) {
        total = len;
    }
    // Some servers answer a ranged request with the whole body; don't download it just to probe.
    drop(resp);

    let filename = headers
        .get(CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_content_disposition);
    let mime = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or(s).trim().to_ascii_lowercase());

    Ok(Probe { final_url, total, ranges, filename, mime })
}

fn friendly_reqwest_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "the connection timed out".to_string()
    } else if err.is_connect() {
        "could not connect".to_string()
    } else if err.is_redirect() {
        "too many redirects".to_string()
    } else {
        err.to_string()
    }
}

/// Extract a filename from a Content-Disposition header (`filename*=` wins over `filename=`).
pub fn parse_content_disposition(value: &str) -> Option<String> {
    // filename*=UTF-8''name.ext
    for part in value.split(';') {
        let part = part.trim();
        if part.len() > 10 && part[..10].eq_ignore_ascii_case("filename*=") {
            let raw = &part[10..];
            let encoded = raw.rsplit_once('\'').map(|(_, v)| v).unwrap_or(raw);
            let decoded = percent_encoding::percent_decode_str(encoded).decode_utf8_lossy().trim_matches('"').to_string();
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    for part in value.split(';') {
        let part = part.trim();
        if part.len() > 9 && part[..9].eq_ignore_ascii_case("filename=") {
            let raw = part[9..].trim().trim_matches('"').trim();
            if !raw.is_empty() {
                return Some(raw.to_string());
            }
        }
    }
    None
}

fn filename_from_url(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let segment = parsed.path_segments()?.filter(|s| !s.is_empty()).last()?;
    let decoded = percent_encoding::percent_decode_str(segment).decode_utf8_lossy().to_string();
    if decoded.is_empty() || decoded == "/" {
        None
    } else {
        Some(decoded)
    }
}

fn extension_for_mime(mime: &str) -> Option<&'static str> {
    match mime {
        "video/mp4" => Some("mp4"),
        "video/webm" => Some("webm"),
        "video/x-matroska" => Some("mkv"),
        "video/quicktime" => Some("mov"),
        "audio/mpeg" => Some("mp3"),
        "audio/mp4" | "audio/x-m4a" => Some("m4a"),
        "audio/ogg" => Some("ogg"),
        "audio/flac" => Some("flac"),
        "audio/wav" | "audio/x-wav" => Some("wav"),
        "application/pdf" => Some("pdf"),
        "application/zip" => Some("zip"),
        "application/x-7z-compressed" => Some("7z"),
        "application/x-rar-compressed" | "application/vnd.rar" => Some("rar"),
        "application/x-tar" => Some("tar"),
        "application/gzip" | "application/x-gzip" => Some("gz"),
        "application/x-msdownload" | "application/vnd.microsoft.portable-executable" => Some("exe"),
        "application/x-iso9660-image" => Some("iso"),
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "text/plain" => Some("txt"),
        "text/html" => Some("html"),
        _ => None,
    }
}

/// Choose a safe filename: header name, then URL tail, then title. Adds an extension from the
/// MIME type when the name has none.
pub fn choose_filename(header_name: Option<String>, final_url: &str, title_hint: &str, mime: Option<&str>) -> String {
    let has_valid_ext = |s: &str| {
        Path::new(s)
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| (1..=6).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or(false)
    };
    let url_name = filename_from_url(final_url).filter(|s| !s.trim().is_empty() && s.len() < 200);
    let title_name = || {
        let t = title_hint.trim();
        if t.is_empty() {
            None
        } else {
            // Titles from HTML pages often contain " · host"; strip the separator part.
            Some(t.split(" · ").next().unwrap_or(t).trim().to_string()).filter(|s| !s.is_empty())
        }
    };
    let mut raw = match header_name.filter(|s| !s.trim().is_empty() && s.len() < 200) {
        Some(h) => h,
        None => match url_name {
            // A URL that names a file (…/video.mp4) is the most reliable hint after the header.
            Some(u) if has_valid_ext(&u) => u,
            // Otherwise the page title reads better than a bare endpoint like /get?id=3.
            other => title_name()
                .or(other)
                .unwrap_or_else(|| title_from_url(final_url)),
        },
    };
    raw = raw.replace(['\r', '\n'], " ");
    let has_ext = has_valid_ext(&raw);
    if !has_ext {
        if let Some(ext) = mime.and_then(extension_for_mime) {
            raw.push('.');
            raw.push_str(ext);
        }
    }
    let name = sanitize_filename(&raw, "download");
    if name.is_empty() { "download".to_string() } else { name }
}

pub async fn run(engine: Arc<Engine>, id: String, cancel: Arc<AtomicBool>) -> RunOutcome {
    match run_inner(&engine, &id, &cancel).await {
        Ok(outcome) => match outcome {
            InnerOutcome::Done { path, filename } => {
                engine.update_item(&id, |d| {
                    d.status = TaskStatus::Done;
                    d.progress = Some(1.0);
                    d.downloaded = d.total.max(d.downloaded);
                    d.total = d.total.max(d.downloaded);
                    d.speed_bps = 0;
                    d.eta_secs = Some(0);
                    d.stage = None;
                    d.error = None;
                    d.output_path = Some(path.to_string_lossy().into_owned());
                    if !filename.is_empty() {
                        d.filename = filename;
                    }
                    d.completed_at = Some(crate::models::now_secs());
                    d.auto_resume = false;
                });
                RunOutcome::Done
            }
            InnerOutcome::Paused => RunOutcome::Paused,
        },
        Err(err) if err == "paused" => RunOutcome::Paused,
        Err(err) => RunOutcome::Failed(err),
    }
}

enum InnerOutcome {
    Done { path: PathBuf, filename: String },
    Paused,
}

async fn run_inner(engine: &Arc<Engine>, id: &str, cancel: &Arc<AtomicBool>) -> Result<InnerOutcome, String> {
    let item = engine.item(id).ok_or_else(|| "This download no longer exists.".to_string())?;
    let client = engine.http.clone();
    let original_url = item.url.clone();

    engine.update_item(id, |d| {
        d.status = TaskStatus::Downloading;
        d.stage = Some("Connecting".to_string());
        d.speed_bps = 0;
        d.error = None;
    });

    let probe = probe(&client, &original_url).await?;
    if cancel.load(Ordering::Relaxed) {
        return Ok(InnerOutcome::Paused);
    }

    // Work out the destination file. Reuse the planned path on retries/resumes.
    let save_dir = {
        let dir = engine.item(id).map(|d| d.save_dir.clone()).unwrap_or_default();
        if dir.trim().is_empty() {
            engine.download_dir()
        } else {
            dir
        }
    };
    fs::create_dir_all(&save_dir).map_err(|e| format!("Could not create the download folder {save_dir}: {e}"))?;

    let header_name = probe.filename.clone().or_else(|| {
        engine.item(id).and_then(|d| {
            let existing = d.filename.trim().to_string();
            if existing.is_empty() { None } else { Some(existing) }
        })
    });
    let title_hint = engine.item(id).map(|d| d.title.clone()).unwrap_or_default();
    let filename = choose_filename(header_name, &probe.final_url, &title_hint, probe.mime.as_deref());

    let output_path = match engine.item(id).and_then(|d| d.output_path.clone()) {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => {
            let planned = unique_path(Path::new(&save_dir), &filename);
            let s = planned.to_string_lossy().into_owned();
            engine.update_item(id, |d| {
                d.output_path = Some(s.clone());
                d.filename = filename.clone();
                d.stage = Some("Starting".to_string());
            });
            planned
        }
    };
    engine.update_item(id, |d| {
        d.filename = filename.clone();
        d.stage = Some("Starting".to_string());
    });

    let part = part_path(id);
    let side = sidecar_path(id);

    // Unknown size: a plain streamed download, no resuming.
    if probe.total == 0 {
        return stream_unknown(engine, id, &client, &probe.final_url, &part, &output_path, &filename, cancel).await;
    }

    let wanted_conns = engine.connections_per_download().max(1);
    let plan_segments = |n: u64, total: u64| -> Vec<Segment> {
        let n = n.max(1);
        let chunk = (total + n - 1) / n;
        let mut out = Vec::new();
        let mut start = 0u64;
        while start < total {
            let end = (start + chunk - 1).min(total - 1);
            out.push(Segment { start, end, done: 0 });
            start = end + 1;
        }
        out
    };

    let use_ranges = probe.ranges;
    let state: PartState = if use_ranges {
        let saved = fs::read_to_string(&side).ok().and_then(|t| serde_json::from_str::<PartState>(&t).ok());
        let can_resume = part.exists() && saved.as_ref().map(|s| s.url == original_url && s.total == probe.total && s.ranges).unwrap_or(false);
        if let Some(saved) = saved.filter(|_| can_resume) {
            saved
        } else {
            let n = if probe.total >= MIN_MULTIPART { wanted_conns as u64 } else { 1 };
            PartState { url: original_url.clone(), total: probe.total, segments: plan_segments(n, probe.total), ranges: true }
        }
    } else {
        // Without range support we can only start from zero.
        let _ = fs::remove_file(&part);
        PartState { url: original_url.clone(), total: probe.total, segments: vec![Segment { start: 0, end: probe.total - 1, done: 0 }], ranges: false }
    };

    let total = state.total;
    engine.update_item(id, |d| {
        d.total = total;
        d.downloaded = if use_ranges { state.segments.iter().map(|s| s.done).sum() } else { 0 };
        d.progress = Some((d.downloaded as f64 / total.max(1) as f64) as f32);
        d.connections = state.segments.iter().filter(|s| !s.complete()).count() as u32;
    });

    let file = if use_ranges {
        OpenOptions::new().create(true).read(true).write(true).open(&part).map_err(|e| format!("Could not open the partial file: {e}"))?
    } else {
        File::create(&part).map_err(|e| format!("Could not create the partial file: {e}"))?
    };
    if use_ranges {
        if file.metadata().map(|m| m.len()).unwrap_or(0) != total {
            file.set_len(total).map_err(|e| format!("Could not reserve space for the download: {e}"))?;
        }
    }
    drop(file);

    let segments = Arc::new(Mutex::new(state.segments.clone()));
    let downloaded = Arc::new(AtomicU64::new(if use_ranges { state.segments.iter().map(|s| s.done).sum() } else { 0 }));
    let stop = Arc::new(AtomicBool::new(false));
    let mut joinset: JoinSet<Result<(), String>> = JoinSet::new();

    if use_ranges {
        for seg in state.segments.clone() {
            if seg.complete() {
                continue;
            }
            let client = client.clone();
            let url = probe.final_url.clone();
            let part = part.clone();
            let cancel = cancel.clone();
            let stop = stop.clone();
            let downloaded = downloaded.clone();
            let segments = segments.clone();
            joinset.spawn(async move { fetch_segment(client, url, part, seg, cancel, stop, downloaded, segments).await });
        }
    } else {
        let client = client.clone();
        let url = probe.final_url.clone();
        let part = part.clone();
        let cancel = cancel.clone();
        let stop = stop.clone();
        let downloaded = downloaded.clone();
        let total = probe.total;
        let segments = segments.clone();
        joinset.spawn(async move { stream_plain(client, url, part, total, cancel, stop, downloaded, segments).await });
    }

    // Persist the plan immediately (covers a pause before the first chunk).
    write_sidecar(&side, &PartState { url: original_url.clone(), total, segments: segments.lock().clone(), ranges: use_ranges });

    let mut last_bytes = downloaded.load(Ordering::Relaxed);
    let mut last_tick = Instant::now();
    let mut last_sidecar = Instant::now();
    let mut first_error: Option<String> = None;

    while !joinset.is_empty() {
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(500)) => {
                let now_bytes = downloaded.load(Ordering::Relaxed);
                let elapsed = last_tick.elapsed().as_secs_f64().max(0.05);
                let speed = (now_bytes.saturating_sub(last_bytes) as f64 / elapsed) as u64;
                last_bytes = now_bytes;
                last_tick = Instant::now();
                let rem = total.saturating_sub(now_bytes);
                let eta = if speed > 4096 { Some(rem / speed) } else { None };
                engine.update_item(id, |d| {
                    d.downloaded = now_bytes;
                    d.total = total;
                    d.progress = Some((now_bytes as f64 / total.max(1) as f64) as f32);
                    d.speed_bps = speed;
                    d.eta_secs = eta;
                    let segs = segments.lock();
                    d.connections = segs.iter().filter(|s| !s.complete()).count() as u32;
                    drop(segs);
                    d.stage = Some("Downloading".to_string());
                });
                if last_sidecar.elapsed() > Duration::from_secs(2) {
                    write_sidecar(&side, &PartState { url: original_url.clone(), total, segments: segments.lock().clone(), ranges: use_ranges });
                    last_sidecar = Instant::now();
                }
                if cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) {
                    // Workers notice the flags within one chunk; wait for them below.
                }
            }
            res = joinset.join_next() => {
                match res {
                    Some(Ok(Ok(()))) => {}
                    Some(Ok(Err(e))) => {
                        if first_error.is_none() { first_error = Some(e); }
                        stop.store(true, Ordering::Relaxed);
                    }
                    Some(Err(join_err)) => {
                        if first_error.is_none() { first_error = Some(format!("A download worker stopped unexpectedly: {join_err}")); }
                        stop.store(true, Ordering::Relaxed);
                    }
                    None => break,
                }
            }
        }
    }
    // Drain any tasks that had not been joined yet.
    while joinset.join_next().await.is_some() {}

    let final_segments = segments.lock().clone();
    write_sidecar(&side, &PartState { url: original_url.clone(), total, segments: final_segments.clone(), ranges: use_ranges });
    let final_bytes = downloaded.load(Ordering::Relaxed);

    if cancel.load(Ordering::Relaxed) && first_error.is_none() {
        engine.update_item(id, |d| {
            d.downloaded = final_bytes;
            d.progress = Some((final_bytes as f64 / total.max(1) as f64) as f32);
            d.speed_bps = 0;
            d.eta_secs = None;
            d.connections = 0;
        });
        return Ok(InnerOutcome::Paused);
    }
    if let Some(err) = first_error {
        return Err(err);
    }

    if !final_segments.iter().all(|s| s.complete()) {
        return Err("The server closed the connection before the file was complete.".to_string());
    }
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent).ok();
    }
    if output_path.exists() {
        let _ = fs::remove_file(&output_path);
    }
    fs::rename(&part, &output_path).map_err(|e| format!("Downloaded the file but could not move it into place: {e}"))?;
    clean_partials(id);
    Ok(InnerOutcome::Done { path: output_path, filename })
}

fn write_sidecar(path: &Path, state: &PartState) {
    if let Ok(json) = serde_json::to_vec(state) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

fn update_segment(segments: &Mutex<Vec<Segment>>, index: usize, add: u64) {
    let mut guard = segments.lock();
    if let Some(s) = guard.get_mut(index) {
        s.done = (s.done + add).min(s.end - s.start + 1);
    }
}

#[allow(clippy::too_many_arguments)]
async fn fetch_segment(
    client: Client,
    url: String,
    part: PathBuf,
    mut seg: Segment,
    cancel: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    downloaded: Arc<AtomicU64>,
    segments: Arc<Mutex<Vec<Segment>>>,
) -> Result<(), String> {
    use std::os::windows::fs::FileExt;
    let index = {
        let guard = segments.lock();
        guard.iter().position(|s| s.start == seg.start && s.end == seg.end).unwrap_or(0)
    };
    let file = OpenOptions::new().read(true).write(true).open(&part).map_err(|e| format!("Could not open the partial file: {e}"))?;
    let mut failures = 0u32;

    while !seg.complete() {
        if cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let from = seg.start + seg.done;
        let resp = client
            .get(&url)
            .header(RANGE, format!("bytes={from}-{}", seg.end))
            .header(ACCEPT_ENCODING, "identity")
            .send()
            .await;
        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                failures += 1;
                if failures >= 4 {
                    return Err(format!("Connection lost while downloading: {}", friendly_reqwest_error(&e)));
                }
                tokio::time::sleep(Duration::from_millis(400 * failures as u64)).await;
                continue;
            }
        };
        let status = resp.status();
        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            failures += 1;
            if failures >= 4 {
                return Err(format!("The server kept answering HTTP {} for part of the file.", status.as_u16()));
            }
            let wait = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(failures as u64);
            tokio::time::sleep(Duration::from_millis((wait * 500).min(5000))).await;
            continue;
        }
        if status == StatusCode::OK {
            // Server ignored the Range header. Only safe if we are the only worker and at offset 0.
            let guard = segments.lock();
            let only_one = guard.len() == 1;
            drop(guard);
            if !only_one || from != 0 {
                return Err("The server stopped supporting resume (it ignored a Range request). Try again to restart the download.".to_string());
            }
        } else if status != StatusCode::PARTIAL_CONTENT {
            return Err(format!("The server answered HTTP {} for part of the file.", status.as_u16()));
        }

        let mut stream = resp.bytes_stream();
        let mut wrote_any = false;
        let mut stalled = false;
        loop {
            // A server that stops sending mid-body must not leave the worker waiting forever.
            let next = match tokio::time::timeout(STREAM_IDLE, stream.next()).await {
                Ok(next) => next,
                Err(_) => {
                    stalled = true;
                    None
                }
            };
            let Some(chunk) = next else { break };
            if cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            let bytes = chunk.map_err(|e| format!("Connection lost while downloading: {}", friendly_reqwest_error(&e)))?;
            let mut slice: &[u8] = &bytes;
            while !slice.is_empty() {
                let off = seg.start + seg.done;
                let take = (CHUNK.min(seg.remaining() as usize)).min(slice.len());
                // Loop until every byte of the buffer is written to disk.
                let mut written = 0usize;
                while written < take {
                    let n = file
                        .seek_write(&slice[written..take], off + written as u64)
                        .map_err(|e| format!("Could not write to disk: {e}"))?;
                    if n == 0 {
                        return Err("The disk stopped accepting data (is it full?).".to_string());
                    }
                    written += n;
                }
                seg.done += take as u64;
                downloaded.fetch_add(take as u64, Ordering::Relaxed);
                update_segment(&segments, index, take as u64);
                slice = &slice[take..];
                wrote_any = true;
            }
        }
        if wrote_any && !stalled {
            failures = 0;
        } else if !seg.complete() {
            // The response ended early or went silent while data is still missing: ask again
            // for the rest of the range, and give up after a few tries.
            failures += 1;
            if failures >= 4 {
                return Err(if stalled {
                    "The server stopped sending data before the file was complete. Resume to try again from where it stopped.".to_string()
                } else {
                    "The server sent an empty response before the file was complete.".to_string()
                });
            }
            tokio::time::sleep(Duration::from_millis(400 * failures as u64)).await;
        }
    }
    let _ = file.sync_data();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn stream_plain(
    client: Client,
    url: String,
    part: PathBuf,
    total: u64,
    cancel: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    downloaded: Arc<AtomicU64>,
    segments: Arc<Mutex<Vec<Segment>>>,
) -> Result<(), String> {
    use std::io::Write;
    let resp = client.get(&url).header(ACCEPT_ENCODING, "identity").send().await.map_err(|e| format!("Could not reach the server: {}", friendly_reqwest_error(&e)))?;
    if !resp.status().is_success() {
        return Err(format!("The server answered HTTP {}.", resp.status().as_u16()));
    }
    let mut file = File::create(&part).map_err(|e| format!("Could not create the partial file: {e}"))?;
    let mut stream = resp.bytes_stream();
    loop {
        let chunk = match tokio::time::timeout(STREAM_IDLE, stream.next()).await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(_) => {
                let _ = file.flush();
                return Err("The server stopped sending data before the file was complete. Resume to try again from where it stopped.".to_string());
            }
        };
        if cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) {
            let _ = file.flush();
            return Ok(());
        }
        let bytes = chunk.map_err(|e| format!("Connection lost while downloading: {}", friendly_reqwest_error(&e)))?;
        // Never write past the advertised size, even if the server sends more.
        let done = downloaded.load(Ordering::Relaxed);
        let room = total.saturating_sub(done);
        if room == 0 {
            break;
        }
        let take = (bytes.len() as u64).min(room) as usize;
        if take == 0 {
            continue;
        }
        file.write_all(&bytes[..take]).map_err(|e| format!("Could not write to disk: {e}"))?;
        downloaded.fetch_add(take as u64, Ordering::Relaxed);
        // Keep the single planned segment in step with what reached the disk; the caller decides
        // whether the download finished by checking that the segment is complete.
        update_segment(&segments, 0, take as u64);
        if done + take as u64 >= total {
            break;
        }
    }
    let _ = file.flush();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn stream_unknown(
    engine: &Arc<Engine>,
    id: &str,
    client: &Client,
    url: &str,
    part: &Path,
    output_path: &Path,
    filename: &str,
    cancel: &Arc<AtomicBool>,
) -> Result<InnerOutcome, String> {
    let _ = fs::remove_file(part);
    let resp = client.get(url).header(ACCEPT_ENCODING, "identity").header(USER_AGENT, engine.user_agent()).send().await.map_err(|e| format!("Could not reach the server: {}", friendly_reqwest_error(&e)))?;
    if !resp.status().is_success() {
        return Err(format!("The server answered HTTP {}.", resp.status().as_u16()));
    }
    let mut file = File::create(part).map_err(|e| format!("Could not create the partial file: {e}"))?;
    let mut stream = resp.bytes_stream();
    let mut downloaded = 0u64;
    let mut last_bytes = 0u64;
    let mut last_tick = Instant::now();
    let mut last_update = Instant::now();
    loop {
        let chunk = match tokio::time::timeout(STREAM_IDLE, stream.next()).await {
            Ok(Some(chunk)) => chunk,
            Ok(None) => break,
            Err(_) => {
                let _ = fs::remove_file(part);
                return Err("The server stopped sending data before the file was complete. Try again.".to_string());
            }
        };
        if cancel.load(Ordering::Relaxed) {
            let _ = fs::remove_file(part);
            return Ok(InnerOutcome::Paused);
        }
        let bytes = chunk.map_err(|e| format!("Connection lost while downloading: {}", friendly_reqwest_error(&e)))?;
        use std::io::Write;
        file.write_all(&bytes).map_err(|e| format!("Could not write to disk: {e}"))?;
        downloaded += bytes.len() as u64;
        if last_update.elapsed() >= Duration::from_millis(500) {
            let elapsed = last_tick.elapsed().as_secs_f64().max(0.05);
            let speed = ((downloaded - last_bytes) as f64 / elapsed) as u64;
            last_bytes = downloaded;
            last_tick = Instant::now();
            last_update = Instant::now();
            engine.update_item(id, |d| {
                d.downloaded = downloaded;
                d.total = 0;
                d.progress = None;
                d.speed_bps = speed;
                d.eta_secs = None;
                d.connections = 1;
                d.stage = Some("Downloading".to_string());
            });
        }
    }
    drop(file);
    if output_path.exists() {
        let _ = fs::remove_file(output_path);
    }
    fs::rename(part, output_path).map_err(|e| format!("Downloaded the file but could not move it into place: {e}"))?;
    engine.update_item(id, |d| {
        d.total = downloaded;
        d.downloaded = downloaded;
    });
    Ok(InnerOutcome::Done { path: output_path.to_path_buf(), filename: filename.to_string() })
}

/// If a link is to a commonly-hosted file where a HEAD-like probe would be wasted, callers can
/// still use the full engine. This helper exposes the URL host for classification.
pub fn host_matches(url: &str, domain: &str) -> bool {
    let h = host_of(url);
    h == domain || h.ends_with(&format!(".{domain}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_disposition_plain_and_encoded() {
        assert_eq!(parse_content_disposition("attachment; filename=\"report final.pdf\""), Some("report final.pdf".to_string()));
        assert_eq!(
            parse_content_disposition("attachment; filename=fallback.bin; filename*=UTF-8''My%20File%20%E2%9C%93.mp4"),
            Some("My File ✓.mp4".to_string())
        );
        assert_eq!(parse_content_disposition("inline"), None);
    }

    #[test]
    fn filename_prefers_header_then_url_then_title() {
        assert_eq!(choose_filename(Some("a.zip".into()), "https://x.test/b.zip", "title", None), "a.zip");
        assert_eq!(choose_filename(None, "https://x.test/files/video.mp4?token=1", "title", Some("video/mp4")), "video.mp4");
        assert_eq!(choose_filename(None, "https://x.test/get?id=3", "Cool Clip · x.test", Some("video/mp4")), "Cool Clip.mp4");
        assert!(choose_filename(None, "https://x.test/", "a/b:c", None).contains('_'));
    }

    #[test]
    fn mime_extensions() {
        assert_eq!(extension_for_mime("application/pdf"), Some("pdf"));
        assert_eq!(extension_for_mime("audio/mpeg"), Some("mp3"));
        assert_eq!(extension_for_mime("application/octet-stream"), None);
    }

    #[tokio::test]
    async fn plain_stream_counts_bytes_and_finishes_the_segment() {
        use std::io::{Read, Write as IoWrite};
        use std::net::TcpListener;
        use std::sync::atomic::AtomicBool;

        // A one-shot server that ignores Range requests and simply sends the whole body.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body: Vec<u8> = (0..40_000u32).map(|i| (i * 131 + 7) as u8).collect();
        let served = body.clone();
        let server = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                served.len()
            );
            sock.write_all(head.as_bytes()).unwrap();
            let _ = sock.write_all(&served);
        });

        let part = std::env::temp_dir().join(format!("maglev-plain-stream-test-{}.part", std::process::id()));
        let _ = fs::remove_file(&part);
        let segments = Arc::new(Mutex::new(vec![Segment { start: 0, end: body.len() as u64 - 1, done: 0 }]));
        let downloaded = Arc::new(AtomicU64::new(0));
        let client = Client::builder().build().unwrap();
        let result = stream_plain(
            client,
            format!("http://{addr}/file.bin"),
            part.clone(),
            body.len() as u64,
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
            downloaded.clone(),
            segments.clone(),
        )
        .await;
        server.join().unwrap();

        assert!(result.is_ok(), "plain stream failed: {result:?}");
        assert_eq!(downloaded.load(Ordering::Relaxed), body.len() as u64);
        // The caller decides "finished" from the segment state, so a plain download must count
        // its bytes there too (regression: it used to stay at 0 and report a truncated file).
        assert!(segments.lock()[0].complete());
        assert_eq!(fs::read(&part).unwrap(), body);
        let _ = fs::remove_file(&part);
    }
}
