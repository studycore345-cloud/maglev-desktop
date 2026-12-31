//! Where Maglev keeps its files, and how state is saved.

use std::fs;
use std::path::{Path, PathBuf};

use crate::models::{PersistedState, Settings, STATE_VERSION};

/// `%APPDATA%\MaglevDesktop` (roaming: settings, small state).
pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Roaming")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("MaglevDesktop")
}

/// `%LOCALAPPDATA%\MaglevDesktop` (caches, logs, temporary download state).
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("AppData").join("Local")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("MaglevDesktop")
}

pub fn state_path() -> PathBuf {
    config_dir().join("state.json")
}

pub fn cache_dir() -> PathBuf {
    let dir = data_dir().join("cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn parts_dir() -> PathBuf {
    let dir = data_dir().join("parts");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn logs_dir() -> PathBuf {
    let dir = data_dir().join("logs");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// The folder holding `maglev-desktop.exe`.
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Find a bundled tool (`resources/bin` next to the exe, in the workspace during development, or on PATH).
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let exe_name = if name.ends_with(".exe") { name.to_string() } else { format!("{name}.exe") };

    let mut roots = vec![exe_dir()];
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));

    for root in roots {
        for rel in ["resources/bin", "bin", "resources\\bin"] {
            let p = root.join(rel).join(&exe_name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    // PATH lookup.
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let p = dir.join(&exe_name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn tool_dir(name: &str) -> Option<PathBuf> {
    find_tool(name).and_then(|p| p.parent().map(Path::to_path_buf))
}

pub fn default_download_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let downloads = home.join("Downloads");
    let dir = if downloads.is_dir() { downloads.join("Maglev") } else { home.join("Maglev Downloads") };
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn apply_defaults(settings: &mut Settings) {
    if settings.download_dir.trim().is_empty() {
        settings.download_dir = default_download_dir().to_string_lossy().into_owned();
    }
    settings.max_concurrent = settings.max_concurrent.clamp(1, 8);
    settings.connections_per_download = settings.connections_per_download.clamp(1, 16);
    settings.rss_interval_mins = settings.rss_interval_mins.clamp(5, 1440);
    if settings.subtitle_languages.trim().is_empty() {
        settings.subtitle_languages = "en".to_string();
    }
}

pub fn load_state() -> PersistedState {
    let path = state_path();
    match fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<PersistedState>(&text) {
            Ok(mut state) => {
                state.version = STATE_VERSION;
                apply_defaults(&mut state.settings);
                // Downloads that were mid-flight when the app closed go back in the queue.
                for d in &mut state.downloads {
                    if d.auto_resume && matches!(d.status, crate::models::TaskStatus::Downloading | crate::models::TaskStatus::Resolving) {
                        d.status = crate::models::TaskStatus::Queued;
                        d.speed_bps = 0;
                    }
                    if d.status == crate::models::TaskStatus::Resolving {
                        d.status = crate::models::TaskStatus::Queued;
                    }
                }
                state
            }
            Err(err) => {
                // Keep the damaged file so nothing is silently lost.
                let backup = path.with_extension(format!("damaged-{}.json", crate::models::now_secs()));
                let _ = fs::copy(&path, &backup);
                eprintln!("Maglev: state file could not be read ({err}); starting fresh. Backup: {}", backup.display());
                let mut fresh = PersistedState::default();
                apply_defaults(&mut fresh.settings);
                fresh
            }
        },
        Err(_) => {
            let mut fresh = PersistedState::default();
            apply_defaults(&mut fresh.settings);
            fresh
        }
    }
}

pub fn save_state(state: &PersistedState) -> Result<(), String> {
    let path = state_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Could not create {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &json).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    // Swapping the temp file over the old state is atomic, but on Windows a scanner or another
    // reader can hold the target open for a moment. Retry before falling back, and never delete
    // the old state first: a failed save must leave the previous file in place.
    let mut last_err: Option<std::io::Error> = None;
    for attempt in 0..8 {
        match fs::rename(&tmp, &path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1)));
            }
        }
    }
    // Last resort: write over the old contents in place (works when renaming is what is blocked).
    match fs::write(&path, &json) {
        Ok(()) => {
            let _ = fs::remove_file(&tmp);
            Ok(())
        }
        Err(e) => Err(format!(
            "Could not save {}: {e} (replace failed: {})",
            path.display(),
            last_err.map(|e| e.to_string()).unwrap_or_default()
        )),
    }
}

/// Pick a path that does not collide with an existing file. `name (1).ext`.
pub fn unique_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(filename);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str());
    for n in 1..10000 {
        let name = match ext {
            Some(ext) => format!("{stem} ({n}).{ext}"),
            None => format!("{stem} ({n})"),
        };
        let candidate = dir.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}", crate::models::now_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_names_do_not_collide() {
        let dir = std::env::temp_dir().join(format!("maglev-store-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let name = format!("probe-{}.txt", std::process::id());
        let first = unique_path(&dir, &name);
        assert_eq!(first, dir.join(&name));
        fs::write(&first, b"a").unwrap();
        let second = unique_path(&dir, &name);
        assert_ne!(first, second);
        assert!(second.file_name().unwrap().to_string_lossy().contains("(1)"));
        let _ = fs::remove_dir_all(&dir);
    }
}
