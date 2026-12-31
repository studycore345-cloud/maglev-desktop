//! The download engine: one place that owns app state, queues and runs jobs, keeps
//! torrents, feeds, search and subtitles moving, and persists everything.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use reqwest::header::{ACCEPT, CONTENT_DISPOSITION, CONTENT_TYPE, RANGE};
use uuid::Uuid;

use crate::adblock::AdBlockRuntime;
use crate::download::{http, video, RunOutcome};
use crate::feeds::{self, EpisodeTarget, ParsedEpisode};
use crate::models::*;
use crate::search::{self, SourceOutcome};
use crate::store;
use crate::subtitles::{self, MediaName, SourceOutcomes};
use crate::torrent::{TorrentLife, TorrentManager, TorrentSnapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub kind: ToastKind,
    pub created: Instant,
}

#[derive(Clone, Debug)]
pub struct QualityRequest {
    pub request_id: u64,
    pub info: VideoInfo,
    pub origin: Option<String>,
}

#[derive(Default)]
pub struct SearchState {
    pub query: String,
    pub loading: bool,
    pub outcomes: Vec<SourceOutcome>,
    pub error: Option<String>,
    pub started: Option<Instant>,
    pub history: Vec<String>,
}

pub struct SubtitleState {
    pub filename: String,
    pub video_path: Option<PathBuf>,
    pub download_id: Option<String>,
    pub loading: bool,
    pub media: Option<MediaName>,
    pub outcomes: Vec<SourceOutcomes>,
    pub error: Option<String>,
    pub saved: Option<PathBuf>,
    pub saved_release: String,
    pub searching: bool,
}

impl Default for SubtitleState {
    fn default() -> Self {
        Self {
            filename: String::new(),
            video_path: None,
            download_id: None,
            loading: false,
            media: None,
            outcomes: Vec::new(),
            error: None,
            saved: None,
            saved_release: String::new(),
            searching: false,
        }
    }
}

#[derive(Clone, Default, Debug)]
pub struct AddOptions {
    pub quality: Option<VideoQuality>,
    pub origin: Option<String>,
    pub save_dir: Option<String>,
}

pub type Waker = Arc<dyn Fn() + Send + Sync>;

pub struct Engine {
    pub state: Arc<Mutex<PersistedState>>,
    pub rt: tokio::runtime::Runtime,
    pub http: reqwest::Client,
    pub adblock: Arc<AdBlockRuntime>,
    pub torrent: Arc<TorrentManager>,

    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    running: Mutex<HashSet<String>>,
    removed: Mutex<HashSet<String>>,
    req_counter: AtomicU64,
    dirty: AtomicBool,
    last_save: Mutex<Instant>,
    toast_counter: AtomicU64,
    pub toasts: Mutex<Vec<Toast>>,
    waker: Mutex<Option<Waker>>,
    pub quality_requests: Mutex<Vec<QualityRequest>>,
    pub search: Mutex<SearchState>,
    pub subtitles: Mutex<SubtitleState>,
    feed_checking: Mutex<HashSet<String>>,
    pub feed_checking_any: AtomicBool,
    pub clipboard_seen: Mutex<String>,
    last_feed_sweep: Mutex<i64>,
    pub browser: Mutex<BrowserBridge>,
}

/// Small mailbox the UI (and the WebView) use to tell the engine about pages.
#[derive(Default)]
pub struct BrowserBridge {
    /// URLs of media the browser spotted and the user may want to save.
    pub sniffed: Vec<SniffedMedia>,
    pub pending_save: Option<SaveFromBrowser>,
}

#[derive(Clone, Debug)]
pub struct SniffedMedia {
    pub url: String,
    pub kind: String,
    pub page_url: String,
    pub page_title: String,
    pub size_hint: Option<u64>,
    pub at: Instant,
}

#[derive(Clone, Debug)]
pub struct SaveFromBrowser {
    pub url: String,
    pub page_url: String,
    pub title: String,
}

impl Engine {
    pub fn new(mut persisted: PersistedState, adblock: Arc<AdBlockRuntime>) -> Arc<Self> {
        store::apply_defaults(&mut persisted.settings);
        store::logs_dir();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .thread_name("maglev-engine")
            .build()
            .expect("tokio runtime");

        let http = reqwest::Client::builder()
            .user_agent(user_agent())
            .connect_timeout(Duration::from_secs(20))
            .pool_max_idle_per_host(32)
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let torrent = Arc::new(TorrentManager::new(store::data_dir(), http.clone()));

        Arc::new(Self {
            state: Arc::new(Mutex::new(persisted)),
            rt,
            http,
            adblock,
            torrent,
            cancels: Mutex::new(HashMap::new()),
            running: Mutex::new(HashSet::new()),
            removed: Mutex::new(HashSet::new()),
            req_counter: AtomicU64::new(1),
            dirty: AtomicBool::new(false),
            last_save: Mutex::new(Instant::now() - Duration::from_secs(10)),
            toast_counter: AtomicU64::new(1),
            toasts: Mutex::new(Vec::new()),
            waker: Mutex::new(None),
            quality_requests: Mutex::new(Vec::new()),
            search: Mutex::new(SearchState::default()),
            subtitles: Mutex::new(SubtitleState::default()),
            feed_checking: Mutex::new(HashSet::new()),
            feed_checking_any: AtomicBool::new(false),
            clipboard_seen: Mutex::new(String::new()),
            last_feed_sweep: Mutex::new(0),
            browser: Mutex::new(BrowserBridge::default()),
        })
    }

    pub fn set_waker(&self, waker: Waker) {
        *self.waker.lock() = Some(waker.clone());
        let _ = &waker;
    }

    pub fn wake(&self) {
        if let Some(w) = self.waker.lock().as_ref() {
            w();
        }
    }

    pub fn start(self: &Arc<Self>) {
        let engine = self.clone();
        self.rt.spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(300));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticker.tick().await;
                engine.tick().await;
            }
        });
    }

    // -------------------------------------------------------------------------------------
    // State helpers
    // -------------------------------------------------------------------------------------

    pub fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Relaxed);
        self.wake();
    }

    pub fn save_now(&self) {
        let snapshot = self.state.lock().clone();
        if let Err(e) = store::save_state(&snapshot) {
            eprintln!("Maglev: {e}");
        }
        self.dirty.store(false, Ordering::Relaxed);
        *self.last_save.lock() = Instant::now();
    }

    fn flush_if_due(&self) {
        if !self.dirty.load(Ordering::Relaxed) {
            return;
        }
        if self.last_save.lock().elapsed() < Duration::from_millis(700) {
            return;
        }
        self.save_now();
    }

    pub fn toast(&self, kind: ToastKind, text: impl Into<String>) {
        let id = self.toast_counter.fetch_add(1, Ordering::Relaxed);
        self.toasts.lock().push(Toast { id, text: text.into(), kind, created: Instant::now() });
        if self.toasts.lock().len() > 8 {
            self.toasts.lock().remove(0);
        }
        self.wake();
    }

    pub fn item(&self, id: &str) -> Option<DownloadItem> {
        self.state.lock().downloads.iter().find(|d| d.id == id).cloned()
    }

    pub fn update_item(&self, id: &str, f: impl FnOnce(&mut DownloadItem)) {
        {
            let mut st = self.state.lock();
            if let Some(d) = st.downloads.iter_mut().find(|d| d.id == id) {
                f(d);
            } else {
                return;
            }
        }
        self.mark_dirty();
    }

    pub fn download_dir(&self) -> String {
        let dir = self.state.lock().settings.download_dir.clone();
        if dir.trim().is_empty() {
            store::default_download_dir().to_string_lossy().into_owned()
        } else {
            dir
        }
    }

    pub fn connections_per_download(&self) -> u32 {
        self.state.lock().settings.connections_per_download.clamp(1, 16)
    }

    pub fn user_agent(&self) -> String {
        user_agent()
    }

    fn next_request_id(&self) -> u64 {
        self.req_counter.fetch_add(1, Ordering::Relaxed)
    }

    // -------------------------------------------------------------------------------------
    // Scheduler
    // -------------------------------------------------------------------------------------

    async fn tick(self: &Arc<Self>) {
        self.flush_if_due();
        self.expire_toasts();

        // Queued torrents start right away; torrents keep their own peer budget.
        let mut torrent_jobs: Vec<(String, String, String)> = Vec::new();
        let mut file_jobs: Vec<(String, TaskKind)> = Vec::new();
        {
            let mut st = self.state.lock();
            let max_conc = st.settings.max_concurrent.clamp(1, 8) as usize;
            let running_now = self.running.lock().len();
            let mut room = max_conc.saturating_sub(running_now);
            let running_ids = self.running.lock().clone();
            for d in st.downloads.iter_mut() {
                if d.status != TaskStatus::Queued {
                    continue;
                }
                if d.kind == TaskKind::Torrent {
                    d.status = TaskStatus::Downloading;
                    d.stage = Some("Starting torrent".to_string());
                    d.error = None;
                    torrent_jobs.push((d.id.clone(), d.url.clone(), d.save_dir.clone()));
                } else if !running_ids.contains(&d.id) && room > 0 {
                    d.status = TaskStatus::Downloading;
                    d.error = None;
                    file_jobs.push((d.id.clone(), d.kind));
                    room -= 1;
                }
            }
        }
        if !torrent_jobs.is_empty() || !file_jobs.is_empty() {
            self.mark_dirty();
        }
        for (id, url, save_dir) in torrent_jobs {
            self.spawn_torrent_start(id, url, save_dir);
        }
        for (id, kind) in file_jobs {
            self.spawn_file_job(id, kind);
        }

        self.sync_torrents().await;
        self.feed_sweep().await;
    }

    fn expire_toasts(&self) {
        let mut toasts = self.toasts.lock();
        toasts.retain(|t| t.created.elapsed() < Duration::from_secs(6));
    }

    // -------------------------------------------------------------------------------------
    // File and video jobs
    // -------------------------------------------------------------------------------------

    fn spawn_file_job(self: &Arc<Self>, id: String, kind: TaskKind) {
        if !self.running.lock().insert(id.clone()) {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels.lock().insert(id.clone(), cancel.clone());
        let engine = self.clone();
        self.rt.spawn(async move {
            let outcome = match kind {
                TaskKind::File => http::run(engine.clone(), id.clone(), cancel).await,
                TaskKind::Video | TaskKind::Audio => video::run(engine.clone(), id.clone(), cancel).await,
                TaskKind::Torrent => RunOutcome::Failed("Torrents are handled by the torrent engine.".to_string()),
            };
            engine.finish_job(&id, outcome);
        });
    }

    fn finish_job(self: &Arc<Self>, id: &str, outcome: RunOutcome) {
        self.running.lock().remove(id);
        self.cancels.lock().remove(id);
        if self.removed.lock().contains(id) {
            return;
        }
        match outcome {
            RunOutcome::Done => {
                let (title, filename) = {
                    let mut st = self.state.lock();
                    match st.downloads.iter_mut().find(|d| d.id == id) {
                        Some(d) => {
                            d.status = TaskStatus::Done;
                            d.progress = Some(1.0);
                            d.speed_bps = 0;
                            d.stage = None;
                            d.error = None;
                            d.auto_resume = false;
                            d.connections = 0;
                            d.eta_secs = Some(0);
                            if d.completed_at.is_none() {
                                d.completed_at = Some(now_secs());
                            }
                            (d.title.clone(), d.display_filename())
                        }
                        None => return,
                    }
                };
                let _ = title;
                self.mark_dirty();
                self.toast(ToastKind::Success, format!("Saved {filename}"));
            }
            RunOutcome::Paused => {
                self.update_item(id, |d| {
                    // If the user already pressed Resume again, leave it queued for the scheduler.
                    if d.status != TaskStatus::Queued {
                        d.status = TaskStatus::Paused;
                    }
                    d.speed_bps = 0;
                    d.eta_secs = None;
                    d.stage = None;
                    d.connections = 0;
                });
            }
            RunOutcome::Failed(error) => {
                let title = {
                    let mut st = self.state.lock();
                    match st.downloads.iter_mut().find(|d| d.id == id) {
                        Some(d) => {
                            if d.status == TaskStatus::Queued {
                                // User pressed Resume while the failure was coming in; keep waiting.
                                return;
                            }
                            d.status = TaskStatus::Failed;
                            d.error = Some(error.clone());
                            d.speed_bps = 0;
                            d.eta_secs = None;
                            d.stage = None;
                            d.connections = 0;
                            d.auto_resume = false;
                            d.title.clone()
                        }
                        None => return,
                    }
                };
                self.mark_dirty();
                self.toast(ToastKind::Error, format!("Couldn't finish {title}: {error}"));
            }
        }
    }

    pub fn pause(self: &Arc<Self>, id: &str) {
        let kind = {
            let mut st = self.state.lock();
            let Some(d) = st.downloads.iter_mut().find(|d| d.id == id) else { return };
            if matches!(d.status, TaskStatus::Done | TaskStatus::Paused | TaskStatus::Failed) {
                return;
            }
            d.status = TaskStatus::Paused;
            d.speed_bps = 0;
            d.eta_secs = None;
            d.stage = None;
            d.connections = 0;
            d.auto_resume = false;
            d.kind
        };
        if let Some(flag) = self.cancels.lock().get(id).cloned() {
            flag.store(true, Ordering::Relaxed);
        }
        if kind == TaskKind::Torrent {
            self.spawn_torrent_pause(id.to_string());
        }
        self.mark_dirty();
    }

    pub fn resume(&self, id: &str) {
        let exists = {
            let mut st = self.state.lock();
            match st.downloads.iter_mut().find(|d| d.id == id) {
                Some(d) if matches!(d.status, TaskStatus::Paused | TaskStatus::Failed) => {
                    d.status = TaskStatus::Queued;
                    d.error = None;
                    d.stage = None;
                    d.speed_bps = 0;
                    d.eta_secs = None;
                    d.auto_resume = true;
                    true
                }
                _ => false,
            }
        };
        if exists {
            self.mark_dirty();
        }
    }

    pub fn pause_all(self: &Arc<Self>) {
        let ids: Vec<(String, TaskKind)> = {
            let st = self.state.lock();
            st.downloads
                .iter()
                .filter(|d| d.is_active())
                .map(|d| (d.id.clone(), d.kind))
                .collect()
        };
        for (id, kind) in ids {
            if kind == TaskKind::Torrent {
                self.pause(&id);
            } else {
                self.pause(&id);
            }
        }
    }

    pub fn resume_all(&self) {
        let ids: Vec<String> = {
            let st = self.state.lock();
            st.downloads
                .iter()
                .filter(|d| matches!(d.status, TaskStatus::Paused | TaskStatus::Failed))
                .map(|d| d.id.clone())
                .collect()
        };
        for id in ids {
            self.resume(&id);
        }
    }

    pub fn remove(self: &Arc<Self>, id: &str, delete_files: bool) {
        self.removed.lock().insert(id.to_string());
        if let Some(flag) = self.cancels.lock().get(id).cloned() {
            flag.store(true, Ordering::Relaxed);
        }
        let removed = {
            let mut st = self.state.lock();
            st.downloads.iter().position(|d| d.id == id).map(|idx| st.downloads.remove(idx))
        };
        self.cancels.lock().remove(id);
        if let Some(item) = removed {
            match item.kind {
                TaskKind::Torrent => self.spawn_torrent_remove(id.to_string(), delete_files),
                _ => {
                    http::discard_partials(id);
                    if delete_files {
                        // Finished media files are removed here. A partial file from an interrupted
                        // download lives in Maglev's parts folder and is discarded above.
                        if let Some(path) = item.output_path.as_deref() {
                            let p = PathBuf::from(path);
                            if p.is_file() {
                                let _ = std::fs::remove_file(p);
                            }
                        }
                    }
                }
            }
        }
        self.mark_dirty();
    }

    pub fn clear_finished(self: &Arc<Self>) {
        let ids: Vec<String> = {
            let st = self.state.lock();
            st.downloads
                .iter()
                .filter(|d| matches!(d.status, TaskStatus::Done | TaskStatus::Failed))
                .map(|d| d.id.clone())
                .collect()
        };
        for id in ids {
            self.remove(&id, false);
        }
    }

    // -------------------------------------------------------------------------------------
    // Torrents
    // -------------------------------------------------------------------------------------

    fn spawn_torrent_start(self: &Arc<Self>, id: String, url: String, save_dir: String) {
        let engine = self.clone();
        self.rt.spawn(async move {
            let dir = if save_dir.trim().is_empty() { engine.download_dir() } else { save_dir.clone() };
            match engine.torrent.start(&id, &url, &dir).await {
                Ok(info) => {
                    let paused_meanwhile = {
                        let mut st = engine.state.lock();
                        match st.downloads.iter_mut().find(|d| d.id == id) {
                            Some(d) => {
                                if info.hash.len() == 40 {
                                    d.info_hash = Some(info.hash.clone());
                                }
                                if let Some(name) = info.name.filter(|n| !n.trim().is_empty()) {
                                    d.title = name.clone();
                                    d.filename = name;
                                }
                                if !info.output_folder.is_empty() {
                                    d.output_path = Some(info.output_folder.clone());
                                }
                                if info.total > 0 {
                                    d.total = info.total;
                                    if d.total > 0 && d.downloaded > 0 {
                                        d.progress = Some((d.downloaded as f64 / d.total as f64).clamp(0.0, 1.0) as f32);
                                    }
                                }
                                d.status == TaskStatus::Paused
                            }
                            None => {
                                // Removed while starting; stop it again.
                                true
                            }
                        }
                    };
                    if paused_meanwhile {
                        if let Err(e) = engine.torrent.pause(&id).await {
                            eprintln!("Maglev: could not pause torrent: {e}");
                        }
                    }
                    engine.mark_dirty();
                }
                Err(error) => {
                    if engine.removed.lock().contains(&id) {
                        return;
                    }
                    let title = {
                        let mut st = engine.state.lock();
                        match st.downloads.iter_mut().find(|d| d.id == id) {
                            Some(d) => {
                                if d.status == TaskStatus::Downloading || d.status == TaskStatus::Queued {
                                    d.status = TaskStatus::Failed;
                                    d.error = Some(error.clone());
                                    d.speed_bps = 0;
                                    d.stage = None;
                                    d.auto_resume = false;
                                }
                                d.title.clone()
                            }
                            None => return,
                        }
                    };
                    engine.mark_dirty();
                    engine.toast(ToastKind::Error, format!("Couldn't start {title}: {error}"));
                }
            }
        });
    }

    fn spawn_torrent_pause(self: &Arc<Self>, id: String) {
        let engine = self.clone();
        self.rt.spawn(async move {
            if let Err(e) = engine.torrent.pause(&id).await {
                eprintln!("Maglev: could not pause torrent: {e}");
            }
        });
    }

    fn spawn_torrent_remove(self: &Arc<Self>, id: String, delete_files: bool) {
        let engine = self.clone();
        self.rt.spawn(async move {
            if let Err(e) = engine.torrent.remove(&id, delete_files).await {
                eprintln!("Maglev: could not remove torrent: {e}");
            }
        });
    }

    async fn sync_torrents(self: &Arc<Self>) {
        let candidates: Vec<String> = {
            let st = self.state.lock();
            st.downloads
                .iter()
                .filter(|d| d.kind == TaskKind::Torrent)
                .filter(|d| matches!(d.status, TaskStatus::Downloading | TaskStatus::Done))
                .map(|d| d.id.clone())
                .collect()
        };
        if candidates.is_empty() {
            return;
        }
        let mut snapshots: Vec<(String, TorrentSnapshot)> = Vec::new();
        for id in candidates {
            if let Some(snap) = self.torrent.snapshot(&id).await {
                snapshots.push((id, snap));
            }
        }
        if snapshots.is_empty() {
            return;
        }
        let seed_after_done = self.state.lock().settings.seed_after_done;
        let mut finished_now: Vec<(String, String)> = Vec::new();
        let mut pause_after: Vec<String> = Vec::new();
        let mut changed = false;
        {
            let mut st = self.state.lock();
            for (id, snap) in snapshots {
                let Some(item) = st.downloads.iter_mut().find(|d| d.id == id) else { continue };
                if item.status == TaskStatus::Done {
                    // Seeding: keep the live speed visible.
                    let want_stage = if seed_after_done && snap.life == TorrentLife::Live { Some("Seeding".to_string()) } else { None };
                    if item.speed_bps != snap.speed_bps || item.peers != snap.peers || item.stage != want_stage {
                        item.speed_bps = snap.speed_bps;
                        item.peers = snap.peers;
                        item.stage = want_stage;
                        changed = true;
                    }
                    continue;
                }
                if item.status != TaskStatus::Downloading {
                    continue;
                }
                // Progress from the torrent engine is live state too: remember it so the saved
                // state (and a restart) sees what is already on disk.
                changed = true;
                if let Some(err) = &snap.error {
                    item.status = TaskStatus::Failed;
                    item.error = Some(format!("The torrent stopped: {err}"));
                    item.speed_bps = 0;
                    item.stage = None;
                    item.auto_resume = false;
                    changed = true;
                    continue;
                }
                if snap.total > 0 {
                    item.total = snap.total;
                }
                item.downloaded = snap.downloaded.min(item.total.max(snap.downloaded));
                item.speed_bps = snap.speed_bps;
                item.peers = snap.peers;
                item.connections = snap.peers;
                if !snap.output_folder.is_empty() {
                    item.output_path = Some(snap.output_folder.clone());
                }
                if item.total > 0 {
                    let frac = (item.downloaded as f64 / item.total as f64).clamp(0.0, 1.0) as f32;
                    item.progress = Some(if snap.finished { 1.0 } else { frac });
                    item.eta_secs = if snap.speed_bps > 0 && !snap.finished {
                        Some(item.total.saturating_sub(item.downloaded) / snap.speed_bps)
                    } else {
                        None
                    };
                } else if snap.finished {
                    item.progress = Some(1.0);
                }
                if snap.finished {
                    item.status = TaskStatus::Done;
                    item.progress = Some(1.0);
                    item.eta_secs = Some(0);
                    item.speed_bps = 0;
                    item.stage = if seed_after_done { Some("Seeding".to_string()) } else { None };
                    item.error = None;
                    item.completed_at = Some(now_secs());
                    item.auto_resume = false;
                    if let Some(name) = snap.name.as_ref().filter(|n| !n.trim().is_empty()) {
                        item.title = name.clone();
                        item.filename = name.clone();
                    }
                    finished_now.push((id.clone(), item.title.clone()));
                    if !seed_after_done {
                        pause_after.push(id.clone());
                    }
                } else {
                    item.stage = Some(
                        match snap.life {
                            TorrentLife::Checking => "Checking files",
                            TorrentLife::Live => {
                                if snap.speed_bps > 0 {
                                    "Downloading from peers"
                                } else if snap.peers > 0 {
                                    "Connected, waiting for pieces"
                                } else {
                                    "Finding peers"
                                }
                            }
                            TorrentLife::Paused => "Paused",
                            TorrentLife::Error => "Error",
                        }
                        .to_string(),
                    );
                }
            }
        }
        for id in pause_after {
            let _ = self.torrent.pause(&id).await;
        }
        for (_, title) in finished_now {
            self.toast(ToastKind::Success, format!("Torrent finished: {title}"));
        }
        if changed {
            self.mark_dirty();
        }
    }

    // -------------------------------------------------------------------------------------
    // Adding links
    // -------------------------------------------------------------------------------------

    pub fn add_link(self: &Arc<Self>, input: String, origin: Option<String>) {
        let engine = self.clone();
        self.rt.spawn(async move {
            let opts = AddOptions { origin: origin.clone(), ..Default::default() };
            match engine.resolve_link(input, opts).await {
                Ok(LinkOutcome::StartedFile { id }) | Ok(LinkOutcome::StartedTorrent { id }) => {
                    let title = engine.item(&id).map(|d| d.title).unwrap_or_default();
                    engine.toast(ToastKind::Info, format!("Added {title} to downloads"));
                }
                Ok(LinkOutcome::NeedsQuality { request_id, info }) => {
                    engine.quality_requests.lock().push(QualityRequest { request_id, info, origin });
                }
                Err(e) => engine.toast(ToastKind::Error, e),
            }
            engine.wake();
        });
    }

    pub fn confirm_quality(self: &Arc<Self>, info: &VideoInfo, quality: &VideoQuality, origin: Option<String>, save_dir: Option<String>) {
        let id = self.enqueue_video(info, quality, origin, save_dir);
        let title = self.item(&id).map(|d| d.title).unwrap_or_else(|| info.title.clone());
        self.toast(ToastKind::Info, format!("Added {title} to downloads"));
    }

    pub async fn resolve_link(self: &Arc<Self>, input: String, opts: AddOptions) -> Result<LinkOutcome, String> {
        let raw = input.trim().to_string();
        if raw.is_empty() {
            return Err("Paste a link first.".to_string());
        }
        let lower = raw.to_ascii_lowercase();

        if lower.starts_with("magnet:") {
            let name = magnet_display_name(&raw).unwrap_or_else(|| "Torrent".to_string());
            let hash = magnet_hash(&raw);
            let id = self.enqueue_torrent(&raw, &name, hash, opts.origin, opts.save_dir);
            return Ok(LinkOutcome::StartedTorrent { id });
        }

        if lower.starts_with("http://") || lower.starts_with("https://") {
            let parsed = url::Url::parse(&raw).map_err(|_| "That link doesn't look valid. Check it and paste it again.".to_string())?;
            let path_lower = parsed.path().to_ascii_lowercase();
            if path_lower.ends_with(".torrent") {
                let name = title_from_url(&raw);
                let id = self.enqueue_torrent(&raw, &name, None, opts.origin, opts.save_dir);
                return Ok(LinkOutcome::StartedTorrent { id });
            }
            let host = host_of(&raw);
            if is_video_host(&host) {
                return self.resolve_video_link(&raw, &opts).await;
            }
            match self.probe_kind(&raw).await? {
                ProbeKind::Page => self.resolve_video_link(&raw, &opts).await,
                ProbeKind::File => {
                    let id = self.enqueue_file_with(&raw, None, opts.save_dir, opts.origin);
                    Ok(LinkOutcome::StartedFile { id })
                }
            }
        } else if let Some(rest) = raw.strip_prefix("file://") {
            let p = PathBuf::from(rest);
            return self.enqueue_local_file(&p, opts);
        } else {
            let p = PathBuf::from(&raw);
            if p.is_file() {
                return self.enqueue_local_file(&p, opts);
            }
            Err("That doesn't look like a link. Paste a web link or magnet, or drop a .torrent file.".to_string())
        }
    }

    fn enqueue_local_file(self: &Arc<Self>, path: &Path, opts: AddOptions) -> Result<LinkOutcome, String> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if ext != "torrent" {
            return Err("Only .torrent files can be dropped here. For media files, use the browser tab to find a video to save.".to_string());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
        let dir = store::data_dir().join("torrents");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Could not use the app data folder: {e}"))?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Torrent".to_string());
        let id = Uuid::new_v4().to_string();
        let stored = dir.join(format!("{id}.torrent"));
        std::fs::write(&stored, &bytes).map_err(|e| format!("Could not store the torrent file: {e}"))?;
        let stored_str = stored.to_string_lossy().into_owned();
        self.push_torrent_item(&id, &stored_str, &name, None, opts.origin, opts.save_dir);
        Ok(LinkOutcome::StartedTorrent { id })
    }

    async fn resolve_video_link(self: &Arc<Self>, url: &str, opts: &AddOptions) -> Result<LinkOutcome, String> {
        let info = video::resolve_video(url).await?;
        match &opts.quality {
            Some(q) => {
                let id = self.enqueue_video(&info, q, opts.origin.clone(), opts.save_dir.clone());
                Ok(LinkOutcome::StartedFile { id })
            }
            None => Ok(LinkOutcome::NeedsQuality { request_id: self.next_request_id(), info }),
        }
    }

    async fn probe_kind(&self, url: &str) -> Result<ProbeKind, String> {
        let head = self
            .http
            .head(url)
            .header(ACCEPT, "*/*")
            .timeout(Duration::from_secs(15))
            .send()
            .await;
        let resp = match head {
            Ok(r) if r.status().is_success() || r.status().is_redirection() => r,
            other => {
                let first_err = other.err();
                let retry = self
                    .http
                    .get(url)
                    .header(ACCEPT, "*/*")
                    .header(RANGE, "bytes=0-0")
                    .timeout(Duration::from_secs(15))
                    .send()
                    .await;
                match retry {
                    Ok(r) => r,
                    Err(e) => {
                        return Err(describe_reqwest_error(e, first_err.as_ref()));
                    }
                }
            }
        };
        let status = resp.status();
        if !status.is_success() {
            return Err(match status.as_u16() {
                401 | 403 => format!("This server refused access (HTTP {}). It may need a sign-in or block downloads.", status.as_u16()),
                404 => "The server said this page or file doesn't exist (HTTP 404).".to_string(),
                429 => "The server is rate-limiting requests right now (HTTP 429). Try again in a little while.".to_string(),
                code => format!("The server answered HTTP {code}."),
            });
        }
        let header = |name: reqwest::header::HeaderName| -> String {
            resp.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase()
        };
        let ctype = header(CONTENT_TYPE);
        let disp = header(CONTENT_DISPOSITION);
        let path = url::Url::parse(url).ok().map(|u| u.path().to_ascii_lowercase()).unwrap_or_default();
        let known_ext = has_file_extension(&path);
        let is_html = ctype.starts_with("text/html") || ctype.starts_with("application/xhtml");
        let is_file_type = ctype.starts_with("video/")
            || ctype.starts_with("audio/")
            || ctype.starts_with("image/")
            || ctype.starts_with("application/pdf")
            || ctype.starts_with("application/zip")
            || ctype.starts_with("application/octet-stream")
            || ctype.starts_with("application/x-")
            || ctype.starts_with("text/plain")
            || ctype.starts_with("text/csv")
            || ctype.starts_with("application/json")
            || ctype.starts_with("application/epub");
        let has_disp = disp.contains("attachment") || disp.contains("filename=");
        if is_html && !has_disp && !known_ext {
            Ok(ProbeKind::Page)
        } else if is_file_type || has_disp || known_ext || !is_html && !ctype.is_empty() {
            Ok(ProbeKind::File)
        } else {
            Ok(ProbeKind::Page)
        }
    }

    fn push_torrent_item(&self, id: &str, url: &str, name: &str, hash: Option<String>, origin: Option<String>, save_dir: Option<String>) -> DownloadItem {
        let item = DownloadItem {
            id: id.to_string(),
            title: name.to_string(),
            url: url.to_string(),
            kind: TaskKind::Torrent,
            status: TaskStatus::Queued,
            progress: Some(0.0),
            connections: 0,
            save_dir: save_dir.unwrap_or_default(),
            filename: name.to_string(),
            source_host: host_of(url),
            created_at: now_secs(),
            info_hash: hash,
            auto_resume: true,
            origin,
            ..Default::default()
        };
        self.state.lock().downloads.insert(0, item.clone());
        self.mark_dirty();
        item
    }

    fn enqueue_torrent(&self, url: &str, name: &str, hash: Option<String>, origin: Option<String>, save_dir: Option<String>) -> String {
        let id = Uuid::new_v4().to_string();
        self.push_torrent_item(&id, url, name, hash, origin, save_dir);
        id
    }

    /// Queue a direct web file. Returns the new download id.
    pub fn enqueue_file(&self, url: &str, title: Option<&str>, save_dir: Option<String>, origin: Option<String>) -> String {
        self.enqueue_file_with(url, title, save_dir, origin)
    }

    fn enqueue_file_with(&self, url: &str, title: Option<&str>, save_dir: Option<String>, origin: Option<String>) -> String {
        let id = Uuid::new_v4().to_string();
        let item = DownloadItem {
            id: id.clone(),
            title: title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| title_from_url(url)),
            url: url.to_string(),
            kind: TaskKind::File,
            status: TaskStatus::Queued,
            progress: Some(0.0),
            save_dir: save_dir.unwrap_or_default(),
            source_host: host_of(url),
            created_at: now_secs(),
            auto_resume: true,
            origin,
            ..Default::default()
        };
        self.state.lock().downloads.insert(0, item);
        self.mark_dirty();
        id
    }

    pub fn enqueue_video(&self, info: &VideoInfo, quality: &VideoQuality, origin: Option<String>, save_dir: Option<String>) -> String {
        let id = Uuid::new_v4().to_string();
        let kind = if quality.audio_only { TaskKind::Audio } else { TaskKind::Video };
        let item = DownloadItem {
            id: id.clone(),
            title: info.title.clone(),
            url: info.url.clone(),
            kind,
            status: TaskStatus::Queued,
            progress: Some(0.0),
            total: quality.estimated_bytes.unwrap_or(0),
            save_dir: save_dir.unwrap_or_default(),
            quality: Some(quality.label.clone()),
            source_host: host_of(&info.url),
            created_at: now_secs(),
            format_selector: Some(quality.selector.clone()),
            audio_only: quality.audio_only,
            audio_format: quality.audio_format.clone(),
            auto_resume: true,
            origin,
            ..Default::default()
        };
        self.state.lock().downloads.insert(0, item);
        self.mark_dirty();
        id
    }

    // -------------------------------------------------------------------------------------
    // Torrent search
    // -------------------------------------------------------------------------------------

    pub fn start_torrent_search(self: &Arc<Self>, query: &str) {
        let q = query.trim().to_string();
        if q.is_empty() {
            return;
        }
        {
            let mut s = self.search.lock();
            s.query = q.clone();
            s.loading = true;
            s.error = None;
            s.outcomes.clear();
            s.started = Some(Instant::now());
            s.history.retain(|h| !h.eq_ignore_ascii_case(&q));
            s.history.insert(0, q.clone());
            s.history.truncate(8);
        }
        let engine = self.clone();
        self.rt.spawn(async move {
            let mut outcomes = search::search_all(&engine.http, &q).await;
            for o in &mut outcomes {
                o.results.sort_by(|a, b| b.seeders.cmp(&a.seeders).then(b.size_bytes.cmp(&a.size_bytes)));
            }
            let mut state = engine.search.lock();
            if state.query == q {
                state.outcomes = outcomes;
                state.loading = false;
            }
            drop(state);
            engine.wake();
        });
    }

    // -------------------------------------------------------------------------------------
    // Feeds
    // -------------------------------------------------------------------------------------

    pub fn add_feed(self: &Arc<Self>, url: String) {
        let url = url.trim().to_string();
        if url.is_empty() {
            return;
        }
        let engine = self.clone();
        self.rt.spawn(async move {
            match engine.fetch_feed(&url).await {
                Ok(parsed) => {
                    let auto = engine.state.lock().settings.rss_auto_download;
                    let feed = Feed {
                        id: Uuid::new_v4().to_string(),
                        url: url.clone(),
                        title: if parsed.title.trim().is_empty() { title_from_url(&url) } else { parsed.title.clone() },
                        description: parsed.description.clone(),
                        site_url: parsed.site_url.clone(),
                        auto_download: auto,
                        paused: false,
                        last_checked: Some(now_secs()),
                        created_at: now_secs(),
                        seen: parsed.episodes.iter().map(|e| e.id.clone()).take(4000).collect(),
                        episodes: feeds::merge_episodes(&[], &parsed.episodes),
                        ..Default::default()
                    };
                    let title = feed.title.clone();
                    let count = feed.episodes.len();
                    engine.state.lock().feeds.insert(0, feed);
                    engine.mark_dirty();
                    engine.toast(ToastKind::Success, format!("Added feed {title} · {count} episodes found. New ones will download as they appear."));
                }
                Err(e) => engine.toast(ToastKind::Error, format!("Couldn't add that feed: {e}")),
            }
            engine.wake();
        });
    }

    async fn fetch_feed(&self, url: &str) -> Result<feeds::ParsedFeed, String> {
        let resp = self
            .http
            .get(url)
            .header(ACCEPT, "application/rss+xml, application/atom+xml, application/xml, text/xml, */*")
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| if e.is_timeout() { "the feed took too long to answer".to_string() } else { format!("could not reach the feed ({e})") })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("the feed answered HTTP {}.", status.as_u16()));
        }
        let bytes = resp.bytes().await.map_err(|e| format!("could not read the feed: {e}"))?;
        if bytes.len() > 12 * 1024 * 1024 {
            return Err("the feed is too large.".to_string());
        }
        feeds::parse_feed(&bytes)
    }

    pub fn check_feed(self: &Arc<Self>, id: &str, announce: bool) {
        if !self.feed_checking.lock().insert(id.to_string()) {
            return;
        }
        self.feed_checking_any.store(true, Ordering::Relaxed);
        let engine = self.clone();
        let id = id.to_string();
        self.rt.spawn(async move {
            engine.check_feed_async(id.clone(), announce).await;
            engine.feed_checking.lock().remove(&id);
            if engine.feed_checking.lock().is_empty() {
                engine.feed_checking_any.store(false, Ordering::Relaxed);
            }
            engine.wake();
        });
    }

    async fn feed_sweep(self: &Arc<Self>) {
        let now = now_secs();
        {
            let mut sweep = self.last_feed_sweep.lock();
            if now - *sweep < 20 {
                return;
            }
            *sweep = now;
        }
        if self.feed_checking_any.load(Ordering::Relaxed) {
            return;
        }
        let due: Option<String> = {
            let st = self.state.lock();
            let interval = (st.settings.rss_interval_mins.max(1) as i64) * 60;
            st.feeds
                .iter()
                .filter(|f| !f.paused)
                .find(|f| f.last_checked.map(|t| now - t >= interval).unwrap_or(true))
                .map(|f| f.id.clone())
        };
        if let Some(id) = due {
            self.check_feed(&id, false);
        }
    }

    async fn check_feed_async(self: &Arc<Self>, id: String, announce: bool) {
        let (url, include_words, auto_download, title) = {
            let st = self.state.lock();
            match st.feeds.iter().find(|f| f.id == id) {
                Some(f) => (f.url.clone(), f.include_words.clone(), f.auto_download, f.title.clone()),
                None => return,
            }
        };
        let parsed = match self.fetch_feed(&url).await {
            Ok(p) => p,
            Err(e) => {
                {
                    let mut st = self.state.lock();
                    if let Some(f) = st.feeds.iter_mut().find(|f| f.id == id) {
                        f.last_checked = Some(now_secs());
                        f.last_error = Some(e.clone());
                    }
                }
                self.mark_dirty();
                if announce {
                    self.toast(ToastKind::Error, format!("Couldn't check {title}: {e}"));
                }
                return;
            }
        };

        let new_eps: Vec<ParsedEpisode> = {
            let mut st = self.state.lock();
            let Some(f) = st.feeds.iter_mut().find(|f| f.id == id) else { return };
            let fresh = feeds::new_episodes(&f.seen, &parsed.episodes, &include_words);
            for e in &parsed.episodes {
                if !f.seen.contains(&e.id) {
                    f.seen.push(e.id.clone());
                }
            }
            if f.seen.len() > 6000 {
                let drop_n = f.seen.len() - 6000;
                f.seen.drain(0..drop_n);
            }
            f.episodes = feeds::merge_episodes(&f.episodes, &parsed.episodes);
            if f.episodes.len() > 400 {
                f.episodes.truncate(400);
            }
            if f.title.trim().is_empty() || f.title == "Feed" {
                f.title = parsed.title.clone();
            }
            if f.site_url.is_empty() {
                f.site_url = parsed.site_url.clone();
            }
            if f.description.is_empty() {
                f.description = parsed.description.clone();
            }
            f.last_checked = Some(now_secs());
            f.last_error = None;
            fresh
        };
        self.mark_dirty();

        let global_auto = self.state.lock().settings.rss_auto_download;
        if new_eps.is_empty() {
            if announce {
                self.toast(ToastKind::Info, format!("{title} is up to date."));
            }
            return;
        }
        if !(auto_download && global_auto) {
            self.toast(ToastKind::Info, format!("{title}: {} new episode(s) found. Open the feed to download them.", new_eps.len()));
            return;
        }
        let mut queued = 0usize;
        for ep in new_eps {
            if let Some(download_id) = self.queue_episode(&id, &ep).await {
                queued += 1;
                let mut st = self.state.lock();
                if let Some(f) = st.feeds.iter_mut().find(|f| f.id == id) {
                    if let Some(fe) = f.episodes.iter_mut().find(|x| x.id == ep.id) {
                        fe.downloaded = true;
                        fe.download_id = Some(download_id);
                    }
                }
            }
        }
        if queued > 0 {
            self.toast(ToastKind::Info, format!("{title}: {queued} new episode(s) added to downloads"));
        }
        self.mark_dirty();
    }

    async fn queue_episode(self: &Arc<Self>, feed_id: &str, ep: &ParsedEpisode) -> Option<String> {
        // Do not queue the same episode twice.
        {
            let st = self.state.lock();
            if st.downloads.iter().any(|d| d.origin.as_deref() == Some(feed_id) && d.url == ep.url) {
                return None;
            }
        }
        match feeds::episode_target(ep) {
            EpisodeTarget::Media { url, .. } => Some(self.enqueue_file_with(&url, Some(&ep.title), None, Some(feed_id.to_string()))),
            EpisodeTarget::Page { url } => match video::resolve_video(&url).await {
                Ok(info) => {
                    let best = info
                        .qualities
                        .iter()
                        .find(|q| !q.audio_only)
                        .or_else(|| info.qualities.first())
                        .cloned();
                    match best {
                        Some(q) => Some(self.enqueue_video(&info, &q, Some(feed_id.to_string()), None)),
                        None => None,
                    }
                }
                Err(e) => {
                    self.toast(ToastKind::Error, format!("Couldn't add {}: {e}", ep.title));
                    None
                }
            },
        }
    }

    pub fn download_episode(self: &Arc<Self>, feed_id: &str, episode_id: &str) {
        let (ep, title) = {
            let st = self.state.lock();
            let Some(f) = st.feeds.iter().find(|f| f.id == feed_id) else { return };
            let Some(e) = f.episodes.iter().find(|e| e.id == episode_id) else { return };
            if e.downloaded {
                return;
            }
            (
                ParsedEpisode {
                    id: e.id.clone(),
                    title: e.title.clone(),
                    url: e.url.clone(),
                    enclosure: e.enclosure.clone(),
                    enclosure_type: e.enclosure_type.clone(),
                    published_at: e.published_at,
                },
                f.title.clone(),
            )
        };
        let engine = self.clone();
        let feed_id = feed_id.to_string();
        self.rt.spawn(async move {
            match engine.queue_episode(&feed_id, &ep).await {
                Some(download_id) => {
                    {
                        let mut st = engine.state.lock();
                        if let Some(f) = st.feeds.iter_mut().find(|f| f.id == feed_id) {
                            if let Some(fe) = f.episodes.iter_mut().find(|x| x.id == ep.id) {
                                fe.downloaded = true;
                                fe.download_id = Some(download_id);
                            }
                        }
                    }
                    engine.mark_dirty();
                    engine.toast(ToastKind::Info, format!("Added {} to downloads", ep.title));
                }
                None => engine.toast(ToastKind::Error, format!("Couldn't add {} from {title}.", ep.title)),
            }
        });
    }

    // -------------------------------------------------------------------------------------
    // Subtitles
    // -------------------------------------------------------------------------------------

    pub fn subtitle_search(self: &Arc<Self>, filename: String, video_path: Option<PathBuf>) {
        let (api_key, langs) = {
            let st = self.state.lock();
            (st.settings.opensubtitles_api_key.clone(), st.settings.subtitle_languages.clone())
        };
        {
            let mut s = self.subtitles.lock();
            s.filename = filename.clone();
            s.video_path = video_path;
            s.loading = true;
            s.media = None;
            s.outcomes.clear();
            s.error = None;
            s.saved = None;
            s.saved_release.clear();
            s.download_id = None;
            s.searching = true;
        }
        let engine = self.clone();
        self.rt.spawn(async move {
            let (media, outcomes) = subtitles::search(&engine.http, &filename, &langs, &api_key).await;
            {
                let mut s = engine.subtitles.lock();
                s.media = Some(media);
                s.outcomes = outcomes;
                s.loading = false;
                s.searching = false;
            }
            engine.wake();
        });
    }

    pub fn subtitle_download(self: &Arc<Self>, candidate: SubtitleResult) {
        let (video_path, api_key, username, password) = {
            let s = self.subtitles.lock();
            let Some(p) = s.video_path.clone() else {
                self.toast(ToastKind::Error, "This search isn't linked to a video file, so there is nowhere to save the subtitle.".to_string());
                return;
            };
            let st = self.state.lock();
            (p, st.settings.opensubtitles_api_key.clone(), st.settings.opensubtitles_username.clone(), st.settings.opensubtitles_password.clone())
        };
        let dl_key = format!("{}:{}", candidate.provider, candidate.id);
        {
            let mut s = self.subtitles.lock();
            if s.download_id.as_deref() == Some(dl_key.as_str()) {
                return;
            }
            s.download_id = Some(dl_key.clone());
        }
        let engine = self.clone();
        self.rt.spawn(async move {
            let result = subtitles::download(&engine.http, &candidate, &video_path, &api_key, &username, &password).await;
            {
                let mut s = engine.subtitles.lock();
                if s.download_id.as_deref() == Some(dl_key.as_str()) {
                    s.download_id = None;
                }
                match &result {
                    Ok(path) => {
                        s.saved = Some(path.clone());
                        s.saved_release = candidate.release_name.clone();
                    }
                    Err(_) => {}
                }
            }
            match result {
                Ok(path) => {
                    let as_str = path.to_string_lossy().into_owned();
                    let vstr = video_path.to_string_lossy().into_owned();
                    let mut st = engine.state.lock();
                    for d in st.downloads.iter_mut() {
                        if d.output_path.as_deref() == Some(vstr.as_str()) || d.output_path.as_deref() == Some(as_str.as_str()) {
                            d.subtitle_path = Some(as_str.clone());
                        }
                    }
                    drop(st);
                    engine.mark_dirty();
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "subtitle".to_string());
                    engine.toast(ToastKind::Success, format!("Subtitle saved as {name}"));
                }
                Err(e) => engine.toast(ToastKind::Error, format!("Couldn't save that subtitle: {e}")),
            }
            engine.wake();
        });
    }

    // -------------------------------------------------------------------------------------
    // Browser hand-off
    // -------------------------------------------------------------------------------------

    /// Called when the built-in browser spots a media file or the user presses Save this video.
    pub fn sniff_media(&self, url: String, kind: String, page_url: String, page_title: String, size_hint: Option<u64>) {
        let mut b = self.browser.lock();
        if b.sniffed.iter().any(|s| s.url == url) {
            return;
        }
        b.sniffed.push(SniffedMedia { url, kind, page_url, page_title, size_hint, at: Instant::now() });
        if b.sniffed.len() > 40 {
            b.sniffed.remove(0);
        }
        drop(b);
        self.wake();
    }

    pub fn browser_save(self: &Arc<Self>, req: SaveFromBrowser) {
        let engine = self.clone();
        // Clear any pending request for this page right away so the button is only handled once.
        {
            let mut b = self.browser.lock();
            if b.pending_save.as_ref().map(|p| p.page_url == req.page_url).unwrap_or(false) {
                b.pending_save = None;
            }
        }
        self.rt.spawn(async move {
            let is_direct = looks_like_media_url(&req.url);
            if is_direct {
                let id = engine.enqueue_file_with(&req.url, Some(&req.title), None, None);
                let title = engine.item(&id).map(|d| d.title).unwrap_or_else(|| req.title.clone());
                engine.toast(ToastKind::Info, format!("Added {title} to downloads"));
                return;
            }
            let opts = AddOptions::default();
            match engine.resolve_link(req.url.clone(), opts).await {
                Ok(LinkOutcome::NeedsQuality { request_id, info }) => {
                    engine.quality_requests.lock().push(QualityRequest { request_id, info, origin: None });
                    engine.toast(ToastKind::Info, "Pick a quality to save this video.".to_string());
                }
                Ok(LinkOutcome::StartedFile { id }) | Ok(LinkOutcome::StartedTorrent { id }) => {
                    let title = engine.item(&id).map(|d| d.title).unwrap_or_default();
                    engine.toast(ToastKind::Info, format!("Added {title} to downloads"));
                }
                Err(e) => {
                    // If the page itself can't be extracted, fall back to a sniffed media file on the page.
                    let fallback = {
                        let b = engine.browser.lock();
                        let pos = b.sniffed.iter().rposition(|s| s.page_url == req.page_url);
                        pos.and_then(|i| b.sniffed.get(i).cloned())
                    };
                    if let Some(media) = fallback {
                        let id = engine.enqueue_file_with(&media.url, Some(&req.title), None, None);
                        let title = engine.item(&id).map(|d| d.title).unwrap_or_else(|| req.title.clone());
                        engine.toast(ToastKind::Info, format!("Added {title} to downloads"));
                    } else {
                        engine.toast(ToastKind::Error, e);
                    }
                }
            }
            engine.wake();
        });
    }
}

enum ProbeKind {
    Page,
    File,
}

pub fn user_agent() -> String {
    format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 MaglevDesktop/{}",
        env!("CARGO_PKG_VERSION")
    )
}

fn describe_reqwest_error(e: reqwest::Error, first: Option<&reqwest::Error>) -> String {
    if e.is_timeout() {
        return "The server took too long to answer. Check your connection and try again.".to_string();
    }
    if e.is_connect() {
        return "Couldn't reach the server. Check the link and your connection.".to_string();
    }
    if let Some(f) = first {
        if f.is_timeout() {
            return "The server took too long to answer. Check your connection and try again.".to_string();
        }
    }
    format!("Couldn't reach the server: {e}")
}

fn has_file_extension(path: &str) -> bool {
    let Some(last) = path.rsplit('/').next() else { return false };
    let Some((stem, ext)) = last.rsplit_once('.') else { return false };
    if stem.is_empty() || ext.is_empty() || ext.len() > 5 {
        return false;
    }
    matches!(
        ext,
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "ts" | "mp3" | "m4a" | "flac" | "wav" | "ogg" | "opus" | "zip" | "rar" | "7z" | "tar" | "gz" | "xz" | "iso" | "img" | "pdf" | "epub" | "mobi" | "txt" | "csv" | "json" | "xml" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "exe" | "msi" | "apk" | "deb" | "rpm" | "dmg" | "pkg" | "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "srt" | "vtt" | "bin" | "dat" | "torrent"
    )
}

fn looks_like_media_url(url: &str) -> bool {
    let lower = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    [".mp4", ".webm", ".m4v", ".mov", ".mkv", ".m3u8", ".mpd", ".mp3", ".m4a", ".ogg", ".opus", ".flac", ".wav", ".aac", ".pdf", ".zip"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

pub fn is_video_host(host: &str) -> bool {
    const VIDEO_HOSTS: &[&str] = &[
        "youtube.com", "youtu.be", "youtube-nocookie.com", "instagram.com", "x.com", "twitter.com",
        "tiktok.com", "vimeo.com", "facebook.com", "fb.watch", "twitch.tv", "reddit.com", "redd.it",
        "dailymotion.com", "soundcloud.com", "bilibili.com", "pinterest.com", "threads.net", "snapchat.com",
        "vk.com", "ok.ru", "rumble.com", "odysee.com", "streamable.com", "giphy.com", "ted.com",
        "bandcamp.com", "mixcloud.com", "linkedin.com", "likee.video", "kick.com", "nicovideo.jp",
        "bitchute.com", "newgrounds.com", "weibo.com", "tumblr.com", "medal.tv", "coub.com", "loom.com",
        "vidyard.com", "wistia.com", "cbc.ca", "bbc.co.uk", "bbc.com", "cnn.com", "espn.com", "nbcnews.com",
        "msn.com", "foxnews.com", "cbsnews.com", "pbs.org", "cnbc.com", "bloomberg.com", "9gag.com",
        "imgur.com", "gfycat.com", "vimeo.com", "veoh.com", "youku.com", "iqiyi.com", "douyin.com",
    ];
    let h = host.to_ascii_lowercase();
    VIDEO_HOSTS.iter().any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

pub fn magnet_display_name(magnet: &str) -> Option<String> {
    let (_, query) = magnet.split_once('?')?;
    for part in query.split('&') {
        if let Some(v) = part.strip_prefix("dn=") {
            let decoded = percent_encoding::percent_decode_str(v).decode_utf8_lossy().trim().to_string();
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

pub fn magnet_hash(magnet: &str) -> Option<String> {
    let lower = magnet.to_ascii_lowercase();
    let idx = lower.find("btih:")?;
    let hash: String = magnet[idx + 5..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    if hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hash.to_ascii_uppercase())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnets_parse_name_and_hash() {
        let m = "magnet:?xt=urn:btih:611F70899D4E1D6A9C39CFC925F103DFEF630328&dn=Ubuntu%2024.04%20ISO&tr=udp%3A%2F%2Ftracker.example%3A1337";
        assert_eq!(magnet_display_name(m).as_deref(), Some("Ubuntu 24.04 ISO"));
        assert_eq!(magnet_hash(m).as_deref(), Some("611F70899D4E1D6A9C39CFC925F103DFEF630328"));
        assert!(magnet_hash("magnet:?xt=urn:btih:short").is_none());
    }

    #[test]
    fn video_hosts_are_recognised() {
        assert!(is_video_host("www.youtube.com"));
        assert!(is_video_host("m.youtube.com"));
        assert!(is_video_host("youtu.be"));
        assert!(is_video_host("x.com"));
        assert!(is_video_host("www.tiktok.com"));
        assert!(is_video_host("instagram.com"));
        assert!(!is_video_host("example.com"));
        assert!(!is_video_host("notyoutube.com"));
    }

    #[test]
    fn file_shapes_are_recognised() {
        assert!(has_file_extension("/files/archive.zip"));
        assert!(has_file_extension("/watch/ubuntu.iso"));
        assert!(!has_file_extension("/watch/"));
        assert!(!has_file_extension("/watch/some.longthing"));
        assert!(looks_like_media_url("https://cdn.example.com/a/video.mp4?token=1"));
        assert!(!looks_like_media_url("https://example.com/watch?v=abc"));
    }
}
