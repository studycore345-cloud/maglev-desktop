//! Ad and tracker blocking for the built-in browser, backed by the `adblock` crate
//! (the same filter engine family Maglev's Android core uses).
//!
//! Bundled filter lists are compiled in a background thread at startup so the window appears
//! immediately. Settings can refresh the lists from their upstream URLs; a refresh that fails
//! keeps the previous lists.

#![allow(dead_code)]

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use parking_lot::{Mutex, RwLock};

use crate::models::host_of;
use crate::store::cache_dir;

pub const FILTER_FILES: [(&str, &str); 4] = [
    ("ublock-filters.txt", "https://ublockorigin.github.io/uAssets/filters/filters.txt"),
    ("ublock-privacy.txt", "https://ublockorigin.github.io/uAssets/filters/privacy.txt"),
    ("ublock-badware.txt", "https://ublockorigin.github.io/uAssets/filters/badware.txt"),
    ("ublock-quick-fixes.txt", "https://ublockorigin.github.io/uAssets/filters/quick-fixes.txt"),
];

#[derive(Default)]
pub struct BlockStats {
    pub blocked: AtomicU64,
    pub checked: AtomicU64,
}

#[derive(Clone, Debug, Default)]
pub struct CosmeticRules {
    pub hide_selectors: Vec<String>,
    pub exceptions: HashSet<String>,
    pub generichide: bool,
    pub injected_script: String,
}

pub struct AdBlockRuntime {
    engine: RwLock<Option<Engine>>,
    pub enabled: AtomicBool,
    allowlist: RwLock<HashSet<String>>,
    pub building: AtomicBool,
    pub ready: AtomicBool,
    pub lists_loaded: AtomicUsize,
    pub rules_estimated: AtomicU64,
    pub last_build_ms: AtomicU64,
    pub last_error: Mutex<Option<String>>,
    pub stats: BlockStats,
    pub files_dir: Mutex<PathBuf>,
}

impl AdBlockRuntime {
    pub fn new(enabled: bool, allowlist: &[String]) -> Arc<Self> {
        let runtime = Arc::new(Self {
            engine: RwLock::new(None),
            enabled: AtomicBool::new(enabled),
            allowlist: RwLock::new(allowlist.iter().map(|s| s.to_ascii_lowercase()).collect()),
            building: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            lists_loaded: AtomicUsize::new(0),
            rules_estimated: AtomicU64::new(0),
            last_build_ms: AtomicU64::new(0),
            last_error: Mutex::new(None),
            stats: BlockStats::default(),
            files_dir: Mutex::new(PathBuf::new()),
        });
        runtime
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn set_allowlist(&self, allowlist: &[String]) {
        *self.allowlist.write() = allowlist.iter().map(|s| s.to_ascii_lowercase()).collect();
    }

    pub fn is_allowlisted(&self, host: &str) -> bool {
        let h = host.to_ascii_lowercase();
        if h.is_empty() {
            return false;
        }
        self.allowlist.read().iter().any(|entry| {
            let e = entry.trim().trim_start_matches("*.").trim_start_matches('.');
            !e.is_empty() && (h == e || h.ends_with(&format!(".{e}")))
        })
    }

    pub fn allowlist_entries(&self) -> Vec<String> {
        let mut v: Vec<String> = self.allowlist.read().iter().cloned().collect();
        v.sort();
        v
    }

    /// Candidate folders for bundled filters, in priority order.
    fn bundled_dirs() -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.join("resources").join("filters"));
                dirs.push(dir.join("filters"));
            }
        }
        dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources").join("filters"));
        dirs
    }

    /// Start loading bundled (or cached) lists on a background thread.
    pub fn build_local(self: &Arc<Self>) {
        if self.building.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = self.clone();
        std::thread::Builder::new()
            .name("maglev-adblock-build".to_string())
            .spawn(move || {
                this.build_from_disk(None);
            })
            .ok();
    }

    fn build_from_disk(&self, prefer_dir: Option<PathBuf>) {
        let started = Instant::now();
        let mut dirs = Vec::new();
        if let Some(d) = prefer_dir.clone() {
            dirs.push(d);
        }
        let cached = cache_dir().join("filters");
        dirs.push(cached.clone());
        dirs.extend(Self::bundled_dirs());

        let mut lists: Vec<String> = Vec::new();
        let mut loaded = 0usize;
        for (name, _) in FILTER_FILES {
            let mut found: Option<String> = None;
            for dir in &dirs {
                let path = dir.join(name);
                if let Ok(text) = fs::read_to_string(&path) {
                    if text.len() > 4096 {
                        found = Some(text);
                        break;
                    }
                }
            }
            if let Some(text) = found {
                loaded += 1;
                lists.push(text);
            }
        }
        if lists.is_empty() {
            *self.last_error.lock() = Some("No filter lists were found. Run Refresh filters in Settings.".to_string());
            self.building.store(false, Ordering::SeqCst);
            return;
        }
        let rules: u64 = lists.iter().map(|l| l.lines().filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with(['!', '[', '#'])).count() as u64).sum();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| compile_engine(&lists)));
        match result {
            Ok(engine) => {
                *self.engine.write() = Some(engine);
                *self.files_dir.lock() = prefer_dir.unwrap_or_else(|| dirs.first().cloned().unwrap_or_default());
                self.lists_loaded.store(loaded, Ordering::Relaxed);
                self.rules_estimated.store(rules, Ordering::Relaxed);
                self.last_build_ms.store(started.elapsed().as_millis() as u64, Ordering::Relaxed);
                self.ready.store(true, Ordering::Relaxed);
                *self.last_error.lock() = None;
            }
            Err(_) => {
                *self.last_error.lock() = Some("The filter lists could not be compiled. Try Refresh filters in Settings.".to_string());
            }
        }
        self.building.store(false, Ordering::SeqCst);
    }

    /// Download fresh lists from upstream, cache them, then rebuild. If every download fails
    /// the existing engine stays in place.
    pub async fn refresh(self: &Arc<Self>, client: reqwest::Client) {
        if self.building.swap(true, Ordering::SeqCst) {
            return;
        }
        let cache = cache_dir().join("filters");
        let _ = fs::create_dir_all(&cache);
        let mut downloaded = 0usize;
        let mut errors: Vec<String> = Vec::new();
        for (name, url) in FILTER_FILES {
            match fetch_list(&client, url).await {
                Ok(text) => {
                    let tmp = cache.join(format!("{name}.tmp"));
                    if fs::write(&tmp, &text).is_ok() && fs::rename(&tmp, cache.join(name)).is_ok() {
                        downloaded += 1;
                    } else {
                        errors.push(format!("{name}: could not be saved"));
                    }
                }
                Err(e) => errors.push(format!("{name}: {e}")),
            }
        }
        if downloaded == 0 {
            *self.last_error.lock() = Some(format!("Could not refresh filter lists ({}). Keeping the current lists.", errors.first().cloned().unwrap_or_default()));
            self.building.store(false, Ordering::SeqCst);
            return;
        }
        let this = self.clone();
        let _ = tokio::task::spawn_blocking(move || {
            this.build_from_disk(Some(cache));
            if !errors.is_empty() {
                *this.last_error.lock() = Some(format!("Some lists could not be refreshed: {}", errors.join("; ")));
            }
        })
        .await;
    }

    /// Check a network request. Returns true when it should be blocked.
    pub fn should_block(&self, url: &str, source_url: &str, request_type: &str, method: &str) -> bool {
        if !self.enabled.load(Ordering::Relaxed) || !url.starts_with("http://") && !url.starts_with("https://") {
            return false;
        }
        let url_host = host_of(url);
        let source_host = host_of(source_url);
        // A site on the allowlist loads every request unchecked, including third-party ads.
        // A request whose own host is allowlisted is left alone as well.
        if (!source_host.is_empty() && self.is_allowlisted(&source_host)) || self.is_allowlisted(&url_host) {
            return false;
        }
        let guard = self.engine.read();
        let Some(engine) = guard.as_ref() else { return false };
        self.stats.checked.fetch_add(1, Ordering::Relaxed);
        let req = match Request::new(url, source_url, request_type, if method.is_empty() { "GET" } else { method }) {
            Ok(r) => r,
            Err(_) => return false,
        };
        let result = engine.check_network_request(&req);
        if result.should_block() {
            self.stats.blocked.fetch_add(1, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    pub fn cosmetic_for(&self, url: &str) -> CosmeticRules {
        if !self.enabled.load(Ordering::Relaxed) || (!url.starts_with("http://") && !url.starts_with("https://")) {
            return CosmeticRules::default();
        }
        if self.is_allowlisted(&host_of(url)) {
            return CosmeticRules::default();
        }
        let guard = self.engine.read();
        let Some(engine) = guard.as_ref() else { return CosmeticRules::default() };
        let res = engine.url_cosmetic_resources(url);
        let mut hidden: Vec<String> = res.hide_selectors.into_iter().filter(|s| valid_selector(s)).collect();
        hidden.sort();
        hidden.truncate(2500);
        CosmeticRules { hide_selectors: hidden, exceptions: res.exceptions, generichide: res.generichide, injected_script: res.injected_script }
    }

    /// Class/id selectors that generic cosmetic rules hide. Sent back by the page's script.
    pub fn generic_selectors(&self, classes: &[String], ids: &[String], exceptions: &HashSet<String>) -> Vec<String> {
        if !self.enabled.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let guard = self.engine.read();
        let Some(engine) = guard.as_ref() else { return Vec::new() };
        let classes: Vec<&str> = classes.iter().filter(|c| c.len() <= 80).take(1500).map(|s| s.as_str()).collect();
        let ids: Vec<&str> = ids.iter().filter(|c| c.len() <= 80).take(1500).map(|s| s.as_str()).collect();
        let mut out = engine.hidden_class_id_selectors(classes, ids, exceptions);
        out.retain(|s| valid_selector(s));
        out.truncate(1500);
        out
    }
}

fn compile_engine(lists: &[String]) -> Engine {
    let mut set = FilterSet::new(false);
    for text in lists {
        // UBlock lists contain a few syntax corners the parser skips; cosmetic/network rules still load.
        set.add_filter_list(text.clone(), ParseOptions::default());
    }
    Engine::new_with_filter_set(set)
}

fn valid_selector(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 400 {
        return false;
    }
    // Reject selectors that could break out of the injected stylesheet/JSON. `>` is the normal
    // child combinator and stays allowed; `<` and braces are what could close a style element.
    !t.contains(['{', '}', '<', '\n', '\r']) && !t.contains("</")
}

async fn fetch_list(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, crate::search::user_agent())
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| if e.is_timeout() { "timed out".to_string() } else { e.to_string() })?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if text.len() < 4096 {
        return Err("the answer was too short to be a filter list".to_string());
    }
    Ok(text)
}

/// JS helper injected into pages to report candidate class/id names for generic cosmetic rules.
pub fn cosmetic_scan_script(token: &str) -> String {
    format!(
        r#"(function(){{
  try {{
    var classes = {{}}, ids = {{}};
    var all = document.querySelectorAll('[class],[id]');
    for (var i = 0; i < all.length && i < 4000; i++) {{
      var el = all[i];
      if (el.id) ids[el.id] = 1;
      var cl = el.classList;
      if (cl) for (var j = 0; j < cl.length; j++) classes[cl[j]] = 1;
    }}
    var msg = JSON.stringify({{maglev:'cosmetic', token:'{token}', classes:Object.keys(classes), ids:Object.keys(ids)}});
    if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage(msg);
  }} catch (e) {{}}
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_filters_block_ads_and_respect_allowlist() {
        let mut set = FilterSet::new(false);
        set.add_filter_list("||doubleclick.net^$third-party\n##.ad-banner\n".to_string(), ParseOptions::default());
        let engine = Engine::new_with_filter_set(set);
        let rt = AdBlockRuntime::new(true, &[]);
        *rt.engine.write() = Some(engine);
        rt.ready.store(true, Ordering::Relaxed);
        assert!(rt.should_block("https://ad.doubleclick.net/ddm/ad.js", "https://news.example.com/story", "script", "GET"));
        assert!(!rt.should_block("https://news.example.com/app.js", "https://news.example.com/story", "script", "GET"));
        let c = rt.cosmetic_for("https://news.example.com/story");
        // `##.ad-banner` is a generic cosmetic rule: it is matched against the page's class list.
        assert!(!c.generichide);
        let generic = rt.generic_selectors(&["ad-banner".to_string(), "article".to_string()], &[], &c.exceptions);
        assert!(generic.iter().any(|s| s.contains("ad-banner")));
        rt.set_allowlist(&["news.example.com".to_string()]);
        assert!(!rt.should_block("https://ad.doubleclick.net/ddm/ad.js", "https://news.example.com/story", "script", "GET"));
        assert!(rt.cosmetic_for("https://news.example.com/story").hide_selectors.is_empty());
        rt.set_enabled(false);
        assert!(!rt.should_block("https://ad.doubleclick.net/ddm/ad.js", "https://news.example.com/story", "script", "GET"));
    }

    #[test]
    fn selectors_are_sanitized() {
        assert!(valid_selector(".ad-banner > div"));
        assert!(!valid_selector(".x{}body{display:none}"));
        assert!(!valid_selector(""));
    }
}
