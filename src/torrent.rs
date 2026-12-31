//! Torrent downloads, backed by the `librqbit` crate.
//!
//! Maglev Desktop drives one rqbit session: magnets, `.torrent` files and `.torrent` URLs all
//! become managed torrents whose statistics are mirrored into the normal download list.

#![allow(dead_code)]

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, ListenerOptions, ManagedTorrent,
    Session, SessionOptions, SessionPersistenceConfig, TorrentStatsState,
};
use parking_lot::Mutex as SyncMutex;
use tokio::sync::Mutex as AsyncMutex;

use crate::engine::{magnet_hash, user_agent};
use crate::store;

type ManagedTorrentHandle = Arc<ManagedTorrent>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TorrentLife {
    Checking,
    Live,
    Paused,
    Error,
}

#[derive(Clone, Debug)]
pub struct TorrentSnapshot {
    pub info_hash: String,
    pub name: Option<String>,
    pub total: u64,
    pub downloaded: u64,
    pub uploaded: u64,
    pub speed_bps: u64,
    pub peers: u32,
    pub life: TorrentLife,
    pub error: Option<String>,
    pub output_folder: String,
    pub finished: bool,
}

pub struct StartedTorrent {
    pub hash: String,
    pub name: Option<String>,
    pub total: u64,
    pub output_folder: String,
}

pub struct TorrentManager {
    data_dir: PathBuf,
    http: reqwest::Client,
    session: AsyncMutex<Option<Arc<Session>>>,
    handles: SyncMutex<HashMap<String, ManagedTorrentHandle>>,
}

const DEFAULT_TRACKERS: [&str; 6] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.moeking.me:6969/announce",
    "https://tracker.torrent.eu.org/announce",
];

impl TorrentManager {
    pub fn new(data_dir: PathBuf, http: reqwest::Client) -> Self {
        Self {
            data_dir,
            http,
            session: AsyncMutex::new(None),
            handles: SyncMutex::new(HashMap::new()),
        }
    }

    async fn session(&self) -> Result<Arc<Session>, String> {
        let mut guard = self.session.lock().await;
        if let Some(s) = guard.as_ref() {
            return Ok(s.clone());
        }
        let out = self.data_dir.join("torrents");
        std::fs::create_dir_all(&out).map_err(|e| format!("Could not create the torrents folder: {e}"))?;
        let persist = self.data_dir.join("torrents-state");
        std::fs::create_dir_all(&persist).map_err(|e| format!("Could not create the torrent state folder: {e}"))?;
        let trackers: HashSet<url::Url> = DEFAULT_TRACKERS.iter().filter_map(|t| url::Url::parse(t).ok()).collect();
        let opts = SessionOptions {
            dht: Some(DhtSessionConfig { persistence: None, ..Default::default() }),
            disable_trackers: false,
            persistence: Some(SessionPersistenceConfig::Json { folder: Some(persist) }),
            listen: Some(ListenerOptions::default()),
            peer_limit: Some(80),
            trackers,
            ..Default::default()
        };
        let session = Session::new_with_opts(out, opts)
            .await
            .map_err(|e| format!("Could not start the torrent engine: {e}"))?;
        *guard = Some(session.clone());
        Ok(session)
    }

    /// Add a magnet, http(s) `.torrent` address or local `.torrent` path for a download item.
    pub async fn start(&self, id: &str, url: &str, save_dir: &str) -> Result<StartedTorrent, String> {
        let session = self.session().await?;
        let existing = self.handles.lock().get(id).cloned();
        let handle = match existing {
            Some(h) => h,
            None => {
                let add = if url.starts_with("magnet:") {
                    AddTorrent::Url(Cow::Borrowed(url))
                } else if url.starts_with("http://") || url.starts_with("https://") {
                    let bytes = self.fetch_torrent(url).await?;
                    AddTorrent::TorrentFileBytes(Bytes::from(bytes))
                } else {
                    let path = PathBuf::from(url);
                    let bytes = std::fs::read(&path).map_err(|e| format!("Could not read the torrent file: {e}"))?;
                    AddTorrent::TorrentFileBytes(Bytes::from(bytes))
                };
                let mut opts = AddTorrentOptions { overwrite: true, ..Default::default() };
                if !save_dir.trim().is_empty() {
                    opts.output_folder = Some(save_dir.trim().to_string());
                }
                let response = session
                    .add_torrent(add, Some(opts))
                    .await
                    .map_err(|e| friendly_torrent_error(&e.to_string()))?;
                match response {
                    AddTorrentResponse::Added(_, h) | AddTorrentResponse::AlreadyManaged(_, h) => h,
                    AddTorrentResponse::ListOnly(_) => return Err("The torrent engine only listed the torrent and didn't start it.".to_string()),
                }
            }
        };
        self.handles.lock().insert(id.to_string(), handle.clone());
        // A managed handle restored from the session's own persistence may be sitting paused.
        let stats = handle.stats();
        let (total, paused, finished) = (stats.total_bytes, matches!(stats.state, TorrentStatsState::Paused), stats.finished);
        if paused && !finished {
            let _ = session.unpause(&handle).await;
        }
        Ok(StartedTorrent {
            hash: handle.info_hash().as_string().to_ascii_uppercase(),
            name: handle.name(),
            total,
            output_folder: handle.output_folder().to_string_lossy().into_owned(),
        })
    }

    async fn fetch_torrent(&self, url: &str) -> Result<Vec<u8>, String> {
        let resp = self
            .http
            .get(url)
            .header(reqwest::header::USER_AGENT, user_agent())
            .timeout(Duration::from_secs(25))
            .send()
            .await
            .map_err(|e| if e.is_timeout() { "The .torrent link took too long to answer.".to_string() } else { format!("Could not fetch the .torrent file: {e}") })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("The .torrent link answered HTTP {}.", status.as_u16()));
        }
        let bytes = resp.bytes().await.map_err(|e| format!("Could not read the .torrent file: {e}"))?;
        if bytes.is_empty() || bytes.len() > 32 * 1024 * 1024 {
            return Err("That link did not return a valid .torrent file.".to_string());
        }
        Ok(bytes.to_vec())
    }

    pub async fn pause(&self, id: &str) -> Result<(), String> {
        let handle = self.handles.lock().get(id).cloned();
        let Some(handle) = handle else {
            // Not started yet: nothing is running.
            return Ok(());
        };
        let session = self.session().await?;
        session.pause(&handle).await.map_err(|e| format!("Could not pause the torrent: {e}"))
    }

    pub async fn remove(&self, id: &str, delete_files: bool) -> Result<(), String> {
        let handle = self.handles.lock().remove(id);
        let Some(handle) = handle else { return Ok(()) };
        let session = self.session().await?;
        let hash = handle.info_hash();
        // Make sure a paused handle is not holding file locks, then delete via the session.
        session
            .delete(librqbit::api::TorrentIdOrHash::Hash(hash), delete_files)
            .await
            .map_err(|e| format!("Could not remove the torrent: {e}"))
    }

    pub async fn snapshot(&self, id: &str) -> Option<TorrentSnapshot> {
        let handle = self.handles.lock().get(id).cloned()?;
        let stats = handle.stats();
        let (life, error) = match &stats.state {
            TorrentStatsState::Initializing { paused } => {
                if *paused {
                    (TorrentLife::Paused, None)
                } else {
                    (TorrentLife::Checking, None)
                }
            }
            TorrentStatsState::Live => (TorrentLife::Live, None),
            TorrentStatsState::Paused => (TorrentLife::Paused, None),
            TorrentStatsState::Error => (TorrentLife::Error, stats.error.clone().or_else(|| Some("the torrent engine reported an error".to_string()))),
        };
        #[allow(unused_mut)]
        let (mut speed_bps, mut peers) = match &stats.live {
            Some(live) => (live.download_speed.as_bytes(), live.snapshot.peer_stats.live),
            None => (0, 0),
        };
        let _ = (&mut speed_bps, &mut peers);
        Some(TorrentSnapshot {
            info_hash: handle.info_hash().as_string().to_ascii_uppercase(),
            name: handle.name(),
            total: stats.total_bytes,
            downloaded: stats.progress_bytes,
            uploaded: stats.uploaded_bytes,
            speed_bps,
            peers,
            life,
            error,
            output_folder: handle.output_folder().to_string_lossy().into_owned(),
            finished: stats.finished,
        })
    }

    /// Remove any leftover torrent files from removed items on startup.
    pub fn prune_orphan_torrent_files(&self, keep_ids: &HashSet<String>) {
        let dir = self.data_dir.join("torrents");
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("torrent") {
                    continue;
                }
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                if !keep_ids.contains(&stem) {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
    }

    pub fn torrent_file_dir(&self) -> PathBuf {
        self.data_dir.join("torrents")
    }
}

fn friendly_torrent_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("invalid magnet") || lower.contains("not a valid magnet") || lower.contains("btih") && lower.contains("parse") {
        return "That magnet link doesn't look valid. Check that the whole link was pasted.".to_string();
    }
    if lower.contains("dns") || lower.contains("tcp connect") || lower.contains("connect") {
        return "Couldn't connect to the torrent network. Check your internet connection and try again.".to_string();
    }
    if lower.contains("bencode") || lower.contains("torrent") && lower.contains("parse") || lower.contains("magic") {
        return "That file isn't a valid .torrent. Try downloading it again or use the magnet link.".to_string();
    }
    let cleaned = raw.lines().next().unwrap_or(raw).trim();
    if cleaned.len() > 220 {
        format!("{}…", &cleaned[..220.min(cleaned.len())])
    } else if cleaned.is_empty() {
        "The torrent engine couldn't start this torrent.".to_string()
    } else {
        cleaned.to_string()
    }
}

/// Helper used by callers that only have a magnet string.
pub fn hash_of_magnet(magnet: &str) -> Option<String> {
    magnet_hash(magnet)
}

/// Where local .torrent copies live.
pub fn local_torrent_dir() -> PathBuf {
    store::data_dir().join("torrents")
}
