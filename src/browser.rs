//! The built-in browser: a WebView2 child view embedded under the app's own toolbar.
//!
//! Everything visible to the user (toolbar, shield menu, blockers, "Save this video") is drawn
//! by egui/Rust. The WebView only renders the page itself. Rust hooks the page's network layer to
//! block ads and trackers before they load, applies cosmetic hiding rules, and watches responses
//! so a playing video can be saved with one click.

#![allow(dead_code)]

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    NavigationCompletedEventHandler, NavigationStartingEventHandler, WebMessageReceivedEventHandler,
    WebResourceRequestedEventHandler, WebResourceResponseReceivedEventHandler,
};
use windows::core::{Interface, BOOL, HSTRING, PWSTR};
use windows::Win32::System::Com::IStream;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder, WebViewExtWindows};

use crate::adblock::AdBlockRuntime;
use crate::engine::{Engine, Waker};
use crate::store;

#[derive(Clone, Debug, Default)]
pub struct BrowserShared {
    /// Current page address. Empty while the built-in start page is showing.
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
    /// True when a playable video or audio stream has been seen on this page.
    pub has_media: bool,
}

pub struct Browser {
    webview: WebView,
    core: ICoreWebView2,
    _context: WebContext,
    pub shared: Arc<Mutex<BrowserShared>>,
    visible: bool,
    bounds_key: (f64, f64, f64, f64),
}

fn make_rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x.max(0.0), y.max(0.0)).into(),
        size: LogicalSize::new(width.max(0.0), height.max(0.0)).into(),
    }
}

fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { p.to_string().unwrap_or_default() }
}

fn header_value(headers: &ICoreWebView2HttpResponseHeaders, name: &str) -> String {
    let h = HSTRING::from(name);
    let mut pw = PWSTR::null();
    unsafe {
        if headers.GetHeader(&h, &mut pw).is_ok() {
            take_pwstr(pw)
        } else {
            String::new()
        }
    }
}

fn guess_request_type(uri: &str) -> &'static str {
    let path = uri.split(['?', '#']).next().unwrap_or(uri).to_ascii_lowercase();
    if path.ends_with(".js") || path.ends_with(".mjs") {
        "script"
    } else if path.ends_with(".css") {
        "stylesheet"
    } else if path.ends_with(".png") || path.ends_with(".jpg") || path.ends_with(".jpeg") || path.ends_with(".gif") || path.ends_with(".webp") || path.ends_with(".svg") || path.ends_with(".ico") {
        "image"
    } else if path.ends_with(".mp4") || path.ends_with(".webm") || path.ends_with(".m3u8") || path.ends_with(".mpd") || path.ends_with(".mp3") || path.ends_with(".m4a") || path.ends_with(".ogg") {
        "media"
    } else if path.ends_with(".woff") || path.ends_with(".woff2") || path.ends_with(".ttf") || path.ends_with(".otf") {
        "font"
    } else if path.ends_with(".html") || path.ends_with(".htm") || path.ends_with('/') {
        "document"
    } else {
        "xhr"
    }
}

/// Work out whether a response looks like media worth offering to save.
fn classify_media(uri: &str, content_type: &str) -> Option<(&'static str, bool)> {
    let ctype = content_type.to_ascii_lowercase();
    let path = uri.split(['?', '#']).next().unwrap_or(uri).to_ascii_lowercase();
    let ext = path.rsplit('/').next().and_then(|last| last.rsplit_once('.')).map(|(_, e)| e.to_string()).unwrap_or_default();
    if matches!(ext.as_str(), "ts" | "m4s" | "cmfv" | "cmfa" | "vtt" | "srt" | "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "css" | "js" | "woff" | "woff2") {
        return None;
    }
    if ctype.contains("mpegurl") || ext == "m3u8" {
        return Some(("HLS stream", true));
    }
    if ctype.contains("dash+xml") || ext == "mpd" {
        return Some(("DASH stream", true));
    }
    if ctype.starts_with("video/") || matches!(ext.as_str(), "mp4" | "webm" | "mkv" | "mov" | "m4v" | "avi" | "flv") {
        return Some(("Video file", true));
    }
    if ctype.starts_with("audio/") || matches!(ext.as_str(), "mp3" | "m4a" | "flac" | "wav" | "ogg" | "opus" | "aac") {
        return Some(("Audio", true));
    }
    if uri.contains("googlevideo.com/videoplayback") || uri.contains("youtubei.googleapis.com") && false {
        return Some(("Video stream", true));
    }
    if matches!(ext.as_str(), "pdf" | "zip" | "rar" | "7z" | "gz" | "epub" | "iso" | "exe" | "msi" | "apk" | "dmg") {
        return Some(("File", false));
    }
    None
}

fn resolve_address(input: &str) -> String {
    let raw = input.trim();
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("about:") || lower.starts_with("file:") {
        return raw.to_string();
    }
    let looks_like_host = !raw.contains(' ')
        && raw.contains('.')
        && !raw.starts_with('.')
        && raw.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/' | '?' | '&' | '=' | '%' | '#' | '+' | '~' | '@' | '!' | '$' | '\'' | '(' | ')' | '*' | ',' | ';'));
    if lower.starts_with("localhost") || looks_like_host {
        return format!("https://{raw}");
    }
    format!("https://lite.duckduckgo.com/lite/?q={}", percent_encoding::utf8_percent_encode(raw, percent_encoding::NON_ALPHANUMERIC))
}

fn next_cosmetic_token() -> u64 {
    static TOKEN: AtomicU64 = AtomicU64::new(1);
    TOKEN.fetch_add(1, Ordering::Relaxed)
}

fn run_js(core: &ICoreWebView2, js: &str) {
    let h = HSTRING::from(js);
    unsafe {
        let _ = core.ExecuteScript(&h, None::<&ICoreWebView2ExecuteScriptCompletedHandler>);
    }
}

fn inject_cosmetics(core: &ICoreWebView2, adblock: &Arc<AdBlockRuntime>, url: &str, exceptions: &Arc<Mutex<HashSet<String>>>, token: u64) {
    let rules = adblock.cosmetic_for(url);
    *exceptions.lock() = rules.exceptions.clone();
    let selectors_json = serde_json::to_string(&rules.hide_selectors).unwrap_or_else(|_| "[]".to_string());
    let js = format!(
        r#"(function(){{
  try {{
    var sels = {selectors_json};
    var css = sels.length ? sels.join(',') + '{{display:none !important}}' : '';
    var st = document.getElementById('maglev-hide');
    if (!st) {{ st = document.createElement('style'); st.id = 'maglev-hide'; (document.head || document.documentElement).appendChild(st); }}
    st.textContent = css;
    var scan = function() {{
      try {{
        var classes = {{}}, ids = {{}};
        var all = document.querySelectorAll('[class],[id]');
        for (var i = 0; i < all.length && i < 5000; i++) {{
          var el = all[i];
          if (el.id) ids[el.id] = 1;
          var cl = el.classList;
          if (cl) for (var j = 0; j < cl.length; j++) classes[cl[j]] = 1;
        }}
        var cs = Object.keys(classes).slice(0, 1500), is = Object.keys(ids).slice(0, 1500);
        if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage(JSON.stringify({{maglev:'cosmetic', token:{token}, classes: cs, ids: is}}));
        var medias = document.querySelectorAll('video, audio');
        for (var k = 0; k < medias.length; k++) {{
          var m = medias[k];
          var src = m.currentSrc || m.src || '';
          if (!src) {{ var so = m.querySelector && m.querySelector('source'); if (so) src = so.src || ''; }}
          if (src && /^https?:/i.test(src)) window.chrome.webview.postMessage(JSON.stringify({{maglev:'media', url: src, kind: m.tagName.toLowerCase()}}));
        }}
      }} catch (e) {{}}
    }};
    scan();
    setTimeout(scan, 1200);
    setTimeout(scan, 3500);
  }} catch (e) {{}}
}})();"#
    );
    run_js(core, &js);
    if !rules.injected_script.trim().is_empty() {
        // Scriptlets from filter lists: run them inside a guarded wrapper so a broken rule can't
        // take the page's own scripts down with it.
        let script = format!("(function(){{ try {{ {} \n }} catch (e) {{}} }})();", rules.injected_script);
        run_js(core, &script);
    }
}

fn inject_generic_css(core: &ICoreWebView2, selectors: &[String]) {
    if selectors.is_empty() {
        return;
    }
    let json = serde_json::to_string(selectors).unwrap_or_else(|_| "[]".to_string());
    let js = format!(
        r#"(function(){{ try {{
  var sels = {json};
  if (!sels.length) return;
  var st = document.getElementById('maglev-generic');
  if (!st) {{ st = document.createElement('style'); st.id = 'maglev-generic'; (document.head || document.documentElement).appendChild(st); }}
  st.textContent = sels.join(',') + '{{display:none !important}}';
}} catch (e) {{}} }})();"#
    );
    run_js(core, &js);
}

fn page_hook_script() -> String {
    r#"(function(){
  if (window.__maglevInit) return;
  window.__maglevInit = true;
  function send(o) { try { if (window.chrome && window.chrome.webview) window.chrome.webview.postMessage(JSON.stringify(o)); } catch (e) {} }
  document.addEventListener('play', function (e) {
    var v = e.target;
    if (!v || !v.tagName || !/^(VIDEO|AUDIO)$/.test(v.tagName)) return;
    var src = v.currentSrc || v.src || '';
    if (src && /^https?:/i.test(src)) send({ maglev: 'media', url: src, kind: v.tagName.toLowerCase(), playing: true });
  }, true);
  document.addEventListener('click', function (e) {
    var a = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!a) return;
    var href = a.href || '';
    if (/^magnet:/i.test(href)) { e.preventDefault(); send({ maglev: 'file', url: href }); return; }
    if (/\.torrent(\?|#|$)/i.test(href)) { e.preventDefault(); send({ maglev: 'file', url: href }); return; }
    if (a.hasAttribute('download') && /^https?:/i.test(href)) send({ maglev: 'download', url: href });
  }, true);
  window.addEventListener('message', function (e) {
    try {
      var d = e.data;
      if (typeof d === 'string') d = JSON.parse(d);
      if (d && d.maglev === 'media' && d.url) send({ maglev: 'media', url: d.url, kind: 'embedded' });
    } catch (err) {}
  });
})();"#
    .to_string()
}

impl Browser {
    pub fn create(window: &winit::window::Window, engine: Arc<Engine>, bounds: (f64, f64, f64, f64), waker: Waker) -> Result<Self, String> {
        let bounds_key = bounds;
        let bounds = make_rect(bounds.0, bounds.1, bounds.2, bounds.3);
        let shared = Arc::new(Mutex::new(BrowserShared::default()));
        let cosmetic_token = Arc::new(AtomicU64::new(0));
        let exceptions = Arc::new(Mutex::new(HashSet::new()));

        let data_dir = store::data_dir().join("webview");
        let _ = std::fs::create_dir_all(&data_dir);
        let mut context = WebContext::new(Some(data_dir));

        // Navigation: keep the toolbar state in sync and hand off non-web schemes.
        let nav_shared = shared.clone();
        let nav_engine = engine.clone();
        let nav_waker = waker.clone();
        // Title changes.
        let title_shared = shared.clone();
        let title_waker = waker.clone();
        // Downloads started by the page itself: route them through Maglev's downloader.
        let dl_engine = engine.clone();
        let dl_waker = waker.clone();

        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_bounds(bounds)
            .with_html(home_html())
            .with_background_color((5, 7, 10, 255))
            .with_visible(false)
            .with_devtools(false)
            .with_hotkeys_zoom(true)
            .with_autoplay(true)
            .with_user_agent(crate::engine::user_agent())
            .with_initialization_script(page_hook_script())
            .with_navigation_handler(move |url: String| {
                if url.starts_with("http://") || url.starts_with("https://") {
                    {
                        let mut s = nav_shared.lock();
                        if s.url != url {
                            s.has_media = false;
                        }
                        s.url = url;
                        s.loading = true;
                    }
                    nav_waker();
                    true
                } else if url.starts_with("magnet:") {
                    nav_engine.add_link(url, None);
                    false
                } else if url.starts_with("about:")
                    || url.starts_with("data:")
                    || url.starts_with("blob:")
                    || url.starts_with("javascript:")
                    || url.starts_with("chrome-error:")
                    || url.starts_with("edge:")
                {
                    true
                } else if url.starts_with("file:") {
                    false
                } else {
                    // mailto:, tel:, intent:, external app links: hand to Windows.
                    let _ = open::that_detached(url);
                    false
                }
            })
            .with_document_title_changed_handler(move |title: String| {
                if !title.trim().is_empty() {
                    title_shared.lock().title = title;
                    title_waker();
                }
            })
            .with_download_started_handler(move |url: String, _path: &mut std::path::PathBuf| {
                dl_engine.add_link(url, None);
                dl_waker();
                // Returning false cancels WebView2's own download; Maglev handles the file.
                false
            });

        let webview = builder
            .build_as_child(window)
            .map_err(|e| explain_webview_error(&e.to_string()))?;
        let _ = webview.set_visible(false);

        let core = webview.webview();
        let env = webview.environment();

        unsafe {
            if let Ok(settings) = core.Settings() {
                let _ = settings.SetIsStatusBarEnabled(false);
                let _ = settings.SetAreDefaultContextMenusEnabled(true);
                let _ = settings.SetIsZoomControlEnabled(true);
                let _ = settings.SetAreDevToolsEnabled(false);
                let _ = settings.SetIsBuiltInErrorPageEnabled(true);
            }
        }

        // --- Navigation lifecycle -----------------------------------------------------------
        {
            let s = shared.clone();
            let w = waker.clone();
            let mut token = 0i64;
            unsafe {
                let _ = core.add_NavigationStarting(
                    &NavigationStartingEventHandler::create(Box::new(move |_wv, args| {
                        if let Some(args) = args {
                            let mut pw = PWSTR::null();
                            if args.Uri(&mut pw).is_ok() {
                                let uri = take_pwstr(pw);
                                if uri.starts_with("http://") || uri.starts_with("https://") {
                                    let mut sl = s.lock();
                                    if sl.url != uri {
                                        sl.has_media = false;
                                    }
                                    sl.url = uri;
                                    sl.loading = true;
                                }
                            }
                        }
                        w();
                        Ok(())
                    })),
                    &mut token,
                );
            }
        }
        {
            let s = shared.clone();
            let w = waker.clone();
            let adblock = engine.adblock.clone();
            let exc = exceptions.clone();
            let tok = cosmetic_token.clone();
            let mut token = 0i64;
            unsafe {
                let _ = core.add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |wv, args| {
                        let Some(wv) = wv else { return Ok(()) };
                        let mut success = false;
                        if let Some(a) = args {
                            let mut ok = BOOL(0);
                            if a.IsSuccess(&mut ok).is_ok() {
                                success = ok.as_bool();
                            }
                        }
                        let url = {
                            let mut sl = s.lock();
                            sl.loading = false;
                            let mut back = BOOL(0);
                            let mut fwd = BOOL(0);
                            let _ = wv.CanGoBack(&mut back);
                            let _ = wv.CanGoForward(&mut fwd);
                            sl.can_back = back.as_bool();
                            sl.can_forward = fwd.as_bool();
                            let mut pw = PWSTR::null();
                            if wv.Source(&mut pw).is_ok() {
                                let u = take_pwstr(pw);
                                if u.starts_with("http://") || u.starts_with("https://") {
                                    sl.url = u;
                                }
                            }
                            sl.url.clone()
                        };
                        if success && (url.starts_with("http://") || url.starts_with("https://")) {
                            let t = next_cosmetic_token();
                            tok.store(t, Ordering::Relaxed);
                            inject_cosmetics(&wv, &adblock, &url, &exc, t);
                        }
                        w();
                        Ok(())
                    })),
                    &mut token,
                );
            }
        }

        // --- Request blocking ---------------------------------------------------------------
        {
            let adblock = engine.adblock.clone();
            let s = shared.clone();
            let env = env.clone();
            let mut token = 0i64;
            unsafe {
                let h_all = HSTRING::from("*");
                let _ = core.AddWebResourceRequestedFilter(&h_all, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
                let _ = core.add_WebResourceRequested(
                    &WebResourceRequestedEventHandler::create(Box::new(move |_wv, args| {
                        let Some(args) = args else { return Ok(()) };
                        let req = args.Request()?;
                        let mut pw = PWSTR::null();
                        let _ = req.Uri(&mut pw);
                        let uri = take_pwstr(pw);
                        if uri.is_empty() || (!uri.starts_with("http://") && !uri.starts_with("https://")) {
                            return Ok(());
                        }
                        let source = s.lock().url.clone();
                        let req_type = guess_request_type(&uri);
                        // Never block the page the user is opening.
                        if req_type == "document" && (uri == source || uri == s.lock().url) {
                            return Ok(());
                        }
                        let mut mpw = PWSTR::null();
                        let _ = req.Method(&mut mpw);
                        let method = take_pwstr(mpw);
                        let method = if method.is_empty() { "GET".to_string() } else { method };
                        if adblock.should_block(&uri, &source, req_type, &method) {
                            let reason = HSTRING::from("Blocked by Maglev");
                            let headers = HSTRING::from("Content-Type: text/plain\r\nContent-Length: 0\r\nCache-Control: no-store");
                            let empty: Option<IStream> = None;
                            if let Ok(resp) = env.CreateWebResourceResponse(empty.as_ref(), 403, &reason, &headers) {
                                let _ = args.SetResponse(&resp);
                            }
                        }
                        Ok(())
                    })),
                    &mut token,
                );
            }
        }

        // --- Media sniffing -----------------------------------------------------------------
        {
            let s = shared.clone();
            let engine = engine.clone();
            let w = waker.clone();
            let mut token = 0i64;
            let core2: ICoreWebView2_2 = core.cast().map_err(|e| format!("WebView2 is too old for media detection: {e}"))?;
            unsafe {
                let _ = core2.add_WebResourceResponseReceived(
                    &WebResourceResponseReceivedEventHandler::create(Box::new(move |_wv, args| {
                        let Some(args) = args else { return Ok(()) };
                        let req = match args.Request() {
                            Ok(r) => r,
                            Err(_) => return Ok(()),
                        };
                        let mut pw = PWSTR::null();
                        if req.Uri(&mut pw).is_err() {
                            return Ok(());
                        }
                        let uri = take_pwstr(pw);
                        if !uri.starts_with("http://") && !uri.starts_with("https://") {
                            return Ok(());
                        }
                        let (page_url, page_title) = {
                            let sl = s.lock();
                            (sl.url.clone(), sl.title.clone())
                        };
                        if uri == page_url {
                            return Ok(());
                        }
                        let resp = match args.Response() {
                            Ok(r) => r,
                            Err(_) => return Ok(()),
                        };
                        let mut status = 0i32;
                        let _ = resp.StatusCode(&mut status);
                        if !(200..400).contains(&status) {
                            return Ok(());
                        }
                        let headers = match resp.Headers() {
                            Ok(h) => h,
                            Err(_) => return Ok(()),
                        };
                        let ctype = header_value(&headers, "content-type");
                        let size = header_value(&headers, "content-length").trim().parse::<u64>().ok();
                        if let Some((kind, playable)) = classify_media(&uri, &ctype) {
                            if playable {
                                s.lock().has_media = true;
                            }
                            engine.sniff_media(uri, kind.to_string(), page_url, page_title, size);
                            w();
                        }
                        Ok(())
                    })),
                    &mut token,
                );
            }
        }

        // --- Messages from the page ---------------------------------------------------------
        {
            let engine = engine.clone();
            let s = shared.clone();
            let w = waker.clone();
            let exc = exceptions.clone();
            let tok = cosmetic_token.clone();
            let mut token = 0i64;
            unsafe {
                let _ = core.add_WebMessageReceived(
                    &WebMessageReceivedEventHandler::create(Box::new(move |wv, args| {
                        let (Some(wv), Some(args)) = (wv, args) else { return Ok(()) };
                        let mut pw = PWSTR::null();
                        let text = if args.TryGetWebMessageAsString(&mut pw).is_ok() {
                            take_pwstr(pw)
                        } else {
                            let mut jw = PWSTR::null();
                            if args.WebMessageAsJson(&mut jw).is_ok() {
                                take_pwstr(jw)
                            } else {
                                String::new()
                            }
                        };
                        if text.is_empty() {
                            return Ok(());
                        }
                        let Ok(v) = serde_json::from_str::<Value>(&text) else { return Ok(()) };
                        let kind = v["maglev"].as_str().unwrap_or("");
                        match kind {
                            "page" => {
                                if let Some(title) = v["title"].as_str().filter(|t| !t.trim().is_empty()) {
                                    s.lock().title = title.to_string();
                                }
                                w();
                            }
                            "media" | "download" => {
                                let url = v["url"].as_str().unwrap_or("");
                                if url.starts_with("http://") || url.starts_with("https://") {
                                    let (page_url, page_title) = {
                                        let sl = s.lock();
                                        (sl.url.clone(), sl.title.clone())
                                    };
                                    let kind = if kind == "download" { "File".to_string() } else { v["kind"].as_str().unwrap_or("media").to_string() };
                                    if kind == "video" || kind == "audio" || kind == "embedded" {
                                        s.lock().has_media = true;
                                    }
                                    engine.sniff_media(url.to_string(), kind, page_url, page_title, None);
                                    w();
                                }
                            }
                            "file" => {
                                let url = v["url"].as_str().unwrap_or("");
                                if !url.is_empty() {
                                    engine.add_link(url.to_string(), None);
                                    w();
                                }
                            }
                            "cosmetic" => {
                                let t = v["token"].as_u64().unwrap_or(0);
                                if t != 0 && t == tok.load(Ordering::Relaxed) {
                                    let classes: Vec<String> = v["classes"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
                                    let ids: Vec<String> = v["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
                                    let exceptions = exc.lock().clone();
                                    let selectors = engine.adblock.generic_selectors(&classes, &ids, &exceptions);
                                    inject_generic_css(&wv, &selectors);
                                }
                            }
                            _ => {}
                        }
                        Ok(())
                    })),
                    &mut token,
                );
            }
        }

        Ok(Self {
            webview,
            core,
            _context: context,
            shared,
            visible: false,
            bounds_key,
        })
    }

    pub fn set_bounds(&mut self, x: f64, y: f64, width: f64, height: f64) {
        let key = (x, y, width, height);
        if self.bounds_key != key {
            self.bounds_key = key;
            let _ = self.webview.set_bounds(make_rect(x, y, width, height));
        }
    }

    pub fn set_visible(&mut self, visible: bool) {
        if self.visible != visible {
            self.visible = visible;
            let _ = self.webview.set_visible(visible);
            if visible {
                let _ = self.webview.focus();
            } else {
                // Hand keyboard focus back to the egui window; otherwise typing would keep
                // going to the hidden page instead of the app's own text fields.
                let _ = self.webview.focus_parent();
            }
        }
    }

    /// Move the OS keyboard focus back to the egui window so typing reaches the app's own
    /// fields (the address bar) instead of the web page. The WebView stays visible.
    pub fn focus_parent(&self) {
        let _ = self.webview.focus_parent();
    }

    /// Give keyboard focus to the page, e.g. right after navigating from the address bar.
    pub fn focus_page(&self) {
        let _ = self.webview.focus();
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn navigate(&mut self, input: &str) {
        let raw = input.trim();
        if raw.is_empty() {
            return;
        }
        let target = resolve_address(raw);
        self.load(&target);
    }

    pub fn load(&mut self, url: &str) {
        if url.starts_with("http://") || url.starts_with("https://") {
            let h = HSTRING::from(url);
            unsafe {
                let _ = self.core.Navigate(&h);
            }
        }
    }

    pub fn go_home(&mut self) {
        {
            let mut s = self.shared.lock();
            s.url.clear();
            s.title = "Maglev".to_string();
            s.has_media = false;
            s.loading = false;
        }
        let html = HSTRING::from(home_html());
        unsafe {
            let _ = self.core.NavigateToString(&html);
        }
        let _ = self.webview.focus();
    }

    pub fn back(&mut self) {
        unsafe {
            let _ = self.core.GoBack();
        }
    }

    pub fn forward(&mut self) {
        unsafe {
            let _ = self.core.GoForward();
        }
    }

    pub fn reload(&mut self) {
        if self.shared.lock().url.is_empty() {
            self.go_home();
        } else {
            unsafe {
                let _ = self.core.Reload();
            }
        }
    }

    pub fn stop(&mut self) {
        unsafe {
            let _ = self.core.Stop();
        }
    }

    pub fn eval(&self, js: &str) {
        run_js(&self.core, js);
    }

    pub fn url(&self) -> String {
        self.shared.lock().url.clone()
    }
}

fn explain_webview_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("webview2") && (lower.contains("not found") || lower.contains("failed to find") || lower.contains("class not registered") || lower.contains("cannot find")) || lower.contains("0x80040154") {
        "The built-in browser needs the Microsoft Edge WebView2 Runtime. It ships with Windows 11 and current Windows 10, or you can install it once from Microsoft's website (search for WebView2 Runtime).".to_string()
    } else {
        format!("The built-in browser couldn't start: {raw}")
    }
}

pub fn home_html() -> String {
    r#"<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Maglev</title>
<style>
:root{color-scheme:dark}
*{box-sizing:border-box}
html,body{height:100%}
body{margin:0;background:#05070a;color:#f3f4f6;font-family:'Segoe UI',Inter,system-ui,sans-serif;display:flex;align-items:center;justify-content:center}
.wrap{width:min(680px,90vw);padding:24px 0 60px}
.brand{font-family:Consolas,'Courier New',monospace;font-weight:700;font-size:40px;letter-spacing:.18em;color:#ccff00;margin:0 0 6px}
.tag{color:#9ca3af;font-size:15px;line-height:1.55;margin:0 0 28px}
.tag b{color:#00e5ff;font-weight:600}
form{display:flex;gap:10px}
input{flex:1;background:#0d1117;border:1px solid #1f2937;border-radius:14px;color:#f3f4f6;font-size:16px;padding:15px 18px;outline:none}
input:focus{border-color:#6b7280}
button{background:#ccff00;color:#05070a;border:0;border-radius:14px;font-weight:700;font-size:15px;padding:0 22px;cursor:pointer}
.tiles{display:grid;grid-template-columns:repeat(3,1fr);gap:10px;margin-top:26px}
a.tile{display:block;background:#0d1117;border:1px solid #1f2937;border-radius:14px;padding:14px 16px;color:#f3f4f6;text-decoration:none;font-size:14px}
a.tile:hover{border-color:#ccff00}
a.tile span{display:block;color:#9ca3af;font-size:12px;margin-top:3px}
.note{margin-top:28px;color:#7d8590;font-size:12px;line-height:1.6}
</style></head><body><div class="wrap">
<h1 class="brand">MAGLEV</h1>
<p class="tag">Search the web, or open a video page and press <b>Save this video</b>. Ads and trackers are blocked.</p>
<form action="https://lite.duckduckgo.com/lite/" method="get"><input name="q" placeholder="Search with DuckDuckGo" autofocus autocomplete="off"><button type="submit">Search</button></form>
<div class="tiles">
<a class="tile" href="https://www.youtube.com/">YouTube<span>Save any video in a chosen quality</span></a>
<a class="tile" href="https://www.instagram.com/">Instagram<span>Reels and posts</span></a>
<a class="tile" href="https://x.com/">X<span>Videos from posts</span></a>
<a class="tile" href="https://www.tiktok.com/">TikTok<span>Clips and sounds</span></a>
<a class="tile" href="https://vimeo.com/">Vimeo<span>Films and clips</span></a>
<a class="tile" href="https://en.wikipedia.org/">Wikipedia<span>Read without trackers</span></a>
</div>
<p class="note">Maglev Desktop blocks ad and tracker requests before they load. If a site breaks, add it to the allow list from the shield menu in the toolbar. Streams protected by DRM cannot be saved.</p>
</div></body></html>"#
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_resolve_smartly() {
        assert_eq!(resolve_address("example.com/file.zip"), "https://example.com/file.zip");
        assert_eq!(resolve_address("https://example.com"), "https://example.com");
        assert_eq!(resolve_address("localhost:8080"), "https://localhost:8080");
        assert_eq!(resolve_address("big buck bunny"), "https://lite.duckduckgo.com/lite/?q=big%20buck%20bunny");
        assert_eq!(resolve_address("   "), "https://lite.duckduckgo.com/lite/?q=");
    }

    #[test]
    fn media_classification_finds_streams() {
        assert_eq!(classify_media("https://cdn.example.com/hls/master.m3u8?x=1", "").map(|x| x.0), Some("HLS stream"));
        assert_eq!(classify_media("https://cdn.example.com/v/clip.mp4", "application/octet-stream").map(|x| x.0), Some("Video file"));
        assert_eq!(classify_media("https://cdn.example.com/song", "audio/mpeg").map(|x| x.0), Some("Audio"));
        assert!(classify_media("https://cdn.example.com/seg.ts", "video/mp2t").is_none());
        assert!(classify_media("https://cdn.example.com/app.js", "application/javascript").is_none());
        assert!(classify_media("https://cdn.example.com/page", "text/html").is_none());
    }

    #[test]
    fn request_types_match_extensions() {
        assert_eq!(guess_request_type("https://a.com/x.js"), "script");
        assert_eq!(guess_request_type("https://a.com/x.css?v=1"), "stylesheet");
        assert_eq!(guess_request_type("https://a.com/img.webp"), "image");
        assert_eq!(guess_request_type("https://a.com/v.mp4"), "media");
        assert_eq!(guess_request_type("https://a.com/"), "document");
    }
}
