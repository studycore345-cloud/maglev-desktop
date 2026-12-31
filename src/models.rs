//! Data shared by the UI and the download engine.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};

pub const APP_NAME: &str = "Maglev Desktop";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const STATE_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    #[default]
    File,
    Video,
    Audio,
    Torrent,
}

impl TaskKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "Web file",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Torrent => "Torrent",
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Self::File => "Web files",
            Self::Video => "Videos",
            Self::Audio => "Audio",
            Self::Torrent => "Torrents",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Queued,
    Resolving,
    Downloading,
    Paused,
    Done,
    Failed,
}

impl TaskStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Resolving | Self::Downloading)
    }

    pub fn is_finished(self) -> bool {
        matches!(self, Self::Done)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Resolving => "Finding it",
            Self::Downloading => "Downloading",
            Self::Paused => "Paused",
            Self::Done => "Done",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct DownloadItem {
    pub id: String,
    pub title: String,
    pub url: String,
    pub kind: TaskKind,
    pub status: TaskStatus,
    /// 0.0 to 1.0. `None` means the size is unknown yet.
    pub progress: Option<f32>,
    pub downloaded: u64,
    pub total: u64,
    pub speed_bps: u64,
    pub eta_secs: Option<u64>,
    pub connections: u32,
    pub output_path: Option<String>,
    pub save_dir: String,
    pub filename: String,
    pub error: Option<String>,
    pub stage: Option<String>,
    pub quality: Option<String>,
    pub source_host: String,
    pub created_at: i64,
    pub completed_at: Option<i64>,
    pub info_hash: Option<String>,
    pub subtitle_path: Option<String>,
    /// yt-dlp format selector, stored so a paused video download can resume after a restart.
    pub format_selector: Option<String>,
    pub audio_only: bool,
    pub audio_format: Option<String>,
    /// Set for downloads that were running when the app closed, so they resume on the next launch.
    pub auto_resume: bool,
    /// Used by torrents to name the folder and by RSS items for their origin.
    pub origin: Option<String>,
    pub peers: u32,
}

impl Default for DownloadItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            url: String::new(),
            kind: TaskKind::File,
            status: TaskStatus::Queued,
            progress: Some(0.0),
            downloaded: 0,
            total: 0,
            speed_bps: 0,
            eta_secs: None,
            connections: 0,
            output_path: None,
            save_dir: String::new(),
            filename: String::new(),
            error: None,
            stage: None,
            quality: None,
            source_host: String::new(),
            created_at: 0,
            completed_at: None,
            info_hash: None,
            subtitle_path: None,
            format_selector: None,
            audio_only: false,
            audio_format: None,
            auto_resume: false,
            origin: None,
            peers: 0,
        }
    }
}

impl DownloadItem {
    pub fn is_active(&self) -> bool {
        self.status.is_active()
    }

    pub fn is_finished(&self) -> bool {
        self.status == TaskStatus::Done
    }

    /// Fraction for the progress bar. Unknown totals stay indeterminate.
    pub fn fraction(&self) -> f32 {
        self.progress.unwrap_or(0.0).clamp(0.0, 1.0)
    }

    pub fn display_size(&self) -> String {
        if self.total > 0 {
            format_size(self.total)
        } else if self.downloaded > 0 {
            format_size(self.downloaded)
        } else {
            "Size unknown".to_string()
        }
    }

    pub fn display_filename(&self) -> String {
        if !self.filename.is_empty() {
            return self.filename.clone();
        }
        if !self.title.is_empty() {
            return self.title.clone();
        }
        self.url.clone()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentChoice {
    #[default]
    Lime,
    Cyan,
    Orange,
    Pink,
    Violet,
}

impl AccentChoice {
    pub const ALL: [AccentChoice; 5] = [
        Self::Lime,
        Self::Cyan,
        Self::Orange,
        Self::Pink,
        Self::Violet,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Lime => "Lime",
            Self::Cyan => "Cyan",
            Self::Orange => "Orange",
            Self::Pink => "Pink",
            Self::Violet => "Violet",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontStyle {
    #[default]
    Clean,
    Retro,
    Mono,
}

impl FontStyle {
    pub const ALL: [FontStyle; 3] = [Self::Clean, Self::Retro, Self::Mono];
    pub fn label(self) -> &'static str {
        match self {
            Self::Clean => "Clean",
            Self::Retro => "Retro",
            Self::Mono => "Mono",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    pub accent: AccentChoice,
    pub font_style: FontStyle,
    pub download_dir: String,
    /// How many file/video jobs may run at once (torrents have their own peer budget).
    pub max_concurrent: u32,
    /// Parallel HTTP connections per file download.
    pub connections_per_download: u32,
    pub clipboard_watch: bool,
    pub adblock_enabled: bool,
    /// Per-site exceptions, lower-case hostnames.
    pub adblock_allowlist: Vec<String>,
    pub opensubtitles_api_key: String,
    pub opensubtitles_username: String,
    pub opensubtitles_password: String,
    pub subtitle_languages: String,
    pub rss_interval_mins: u32,
    pub rss_auto_download: bool,
    pub seed_after_done: bool,
    pub notify_on_done: bool,
    pub seen_welcome: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::Dark,
            accent: AccentChoice::Lime,
            font_style: FontStyle::Clean,
            download_dir: String::new(),
            max_concurrent: 3,
            connections_per_download: 8,
            clipboard_watch: true,
            adblock_enabled: true,
            adblock_allowlist: Vec::new(),
            opensubtitles_api_key: String::new(),
            opensubtitles_username: String::new(),
            opensubtitles_password: String::new(),
            subtitle_languages: "en".to_string(),
            rss_interval_mins: 15,
            rss_auto_download: true,
            seed_after_done: false,
            notify_on_done: true,
            seen_welcome: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct BrowserHistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct FeedEpisode {
    pub id: String,
    pub title: String,
    pub url: String,
    /// Direct media URL from the item's enclosure, kept so a manual download does not
    /// have to resolve the episode's web page.
    pub enclosure: Option<String>,
    pub enclosure_type: Option<String>,
    pub published_at: Option<i64>,
    pub downloaded: bool,
    pub download_id: Option<String>,
}

impl Default for FeedEpisode {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            url: String::new(),
            enclosure: None,
            enclosure_type: None,
            published_at: None,
            downloaded: false,
            download_id: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Feed {
    pub id: String,
    pub url: String,
    pub title: String,
    pub description: String,
    pub site_url: String,
    pub auto_download: bool,
    /// Only episodes whose title contains one of these words (comma separated, empty = every episode).
    pub include_words: String,
    pub paused: bool,
    pub last_checked: Option<i64>,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub seen: Vec<String>,
    pub episodes: Vec<FeedEpisode>,
}

impl Default for Feed {
    fn default() -> Self {
        Self {
            id: String::new(),
            url: String::new(),
            title: String::new(),
            description: String::new(),
            site_url: String::new(),
            auto_download: true,
            include_words: String::new(),
            paused: false,
            last_checked: None,
            last_error: None,
            created_at: 0,
            seen: Vec::new(),
            episodes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PersistedState {
    pub version: u32,
    pub downloads: Vec<DownloadItem>,
    pub feeds: Vec<Feed>,
    pub settings: Settings,
    pub history: Vec<BrowserHistoryEntry>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            downloads: Vec::new(),
            feeds: Vec::new(),
            settings: Settings::default(),
            history: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Rich results returned by the engine to the UI
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoQuality {
    pub id: String,
    pub label: String,
    pub note: String,
    pub badge: Option<String>,
    /// yt-dlp `-f` expression.
    pub selector: String,
    pub estimated_bytes: Option<u64>,
    pub audio_only: bool,
    pub audio_format: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoInfo {
    pub url: String,
    pub title: String,
    pub uploader: String,
    pub duration_secs: Option<u64>,
    pub thumbnail: Option<String>,
    pub extractor: String,
    pub qualities: Vec<VideoQuality>,
    pub webpage_url: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TorrentResult {
    pub source: String,
    pub name: String,
    pub magnet: String,
    pub info_hash: String,
    pub size_bytes: u64,
    pub seeders: u32,
    pub leechers: u32,
    pub category: String,
    pub published_at: Option<i64>,
    pub detail_url: Option<String>,
    pub torrent_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubtitleResult {
    pub provider: String,
    pub provider_name: String,
    pub language: String,
    pub release_name: String,
    pub downloads: Option<u64>,
    /// Opaque provider-specific id/path used for downloading.
    pub id: String,
    pub download_url: Option<String>,
    pub format: String,
    pub score: i32,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum LinkOutcome {
    StartedFile { id: String },
    StartedTorrent { id: String },
    NeedsQuality { request_id: u64, info: VideoInfo },
}

// ---------------------------------------------------------------------------
// Small formatters used across the UI
// ---------------------------------------------------------------------------

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes == 0 {
        return "0 B".to_string();
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", bytes)
    } else if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

pub fn format_speed(bytes_per_sec: u64) -> String {
    if bytes_per_sec == 0 {
        "—".to_string()
    } else {
        format!("{}/s", format_size(bytes_per_sec))
    }
}

pub fn format_eta(seconds: Option<u64>) -> String {
    match seconds {
        None => "—".to_string(),
        Some(0) => "any moment".to_string(),
        Some(s) if s < 60 => format!("{s}s left"),
        Some(s) if s < 3600 => format!("{}m {:02}s left", s / 60, s % 60),
        Some(s) => format!("{}h {:02}m left", s / 3600, (s % 3600) / 60),
    }
}

pub fn format_duration(seconds: Option<u64>) -> String {
    let Some(s) = seconds else {
        return String::new();
    };
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn now_secs() -> i64 {
    now_millis() / 1000
}

pub fn format_date_ago(ts: i64) -> String {
    let now = now_secs();
    let delta = (now - ts).max(0);
    if delta < 60 {
        "just now".to_string()
    } else if delta < 3600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86400 {
        format!("{}h ago", delta / 3600)
    } else if delta < 7 * 86400 {
        format!("{}d ago", delta / 86400)
    } else {
        chrono::DateTime::from_timestamp(ts, 0)
            .map(|d| d.format("%b %-d, %Y").to_string())
            .unwrap_or_else(|| "a while ago".to_string())
    }
}

pub fn host_of(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_default()
}

pub fn title_from_url(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return url.to_string();
    };
    let host = parsed.host_str().unwrap_or("file").trim_start_matches("www.");
    if let Some(segments) = parsed.path_segments() {
        if let Some(last) = segments.filter(|s| !s.is_empty()).last() {
            let decoded = percent_encoding::percent_decode_str(last)
                .decode_utf8_lossy()
                .to_string();
            if !decoded.is_empty() {
                return format!("{host} · {decoded}");
            }
        }
    }
    host.to_string()
}

pub fn sanitize_filename(input: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        let ok = !ch.is_control() && !matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        out.push(if ok { ch } else { '_' });
    }
    let trimmed = out.trim().trim_end_matches(['.', ' ']).trim();
    let mut result: String = trimmed.chars().take(150).collect();
    if result.is_empty() {
        result = fallback.to_string();
    }
    // Windows reserved device names.
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if RESERVED.iter().any(|r| result.eq_ignore_ascii_case(r)) {
        result.push('_');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_human_readable() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1536), "1.50 KB");
        assert_eq!(format_size(15 * 1024 * 1024), "15.0 MB");
        assert_eq!(format_size(2 * 1024 * 1024 * 1024), "2.00 GB");
    }

    #[test]
    fn filenames_are_safe_on_windows() {
        assert_eq!(sanitize_filename("a<b>:c?.mp4", "file"), "a_b__c_.mp4");
        assert_eq!(sanitize_filename("CON", "file"), "CON_");
        assert_eq!(sanitize_filename("   ", "fallback"), "fallback");
    }

    #[test]
    fn host_strips_www() {
        assert_eq!(host_of("https://www.youtube.com/watch?v=abc"), "youtube.com");
        assert_eq!(host_of("magnet:?xt=urn:btih:abc"), "");
    }
}
