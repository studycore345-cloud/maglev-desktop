<p align="center">
  <img src="docs/logo.png" alt="Maglev Desktop app icon" width="128" height="128">
</p>

<h1 align="center">Maglev Desktop</h1>

<p align="center"><strong>Maglev for Windows</strong> — one clean window for videos, web files, magnets, torrents, RSS feeds and a private built-in browser.</p>

<p align="center">
  <a href="https://github.com/studycore345-cloud/maglev-desktop/releases/latest/download/Maglev-Desktop-Setup-0.1.0.exe"><img src="https://img.shields.io/badge/Download_installer-Maglev--Desktop--Setup--0.1.0.exe-ff7a45?style=for-the-badge&amp;logo=windows11&amp;logoColor=white" alt="Download installer for Windows"></a>
  <a href="https://github.com/studycore345-cloud/maglev-desktop/releases/latest/download/Maglev-Desktop-0.1.0-windows-x64.zip"><img src="https://img.shields.io/badge/Portable_ZIP-download-3d444d?style=for-the-badge" alt="Portable ZIP"></a>
  <a href="https://github.com/studycore345-cloud/maglev-desktop/releases"><img src="https://img.shields.io/badge/All_releases-GitHub-181717?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="All releases"></a>
  <img src="https://img.shields.io/badge/license-GPL--3.0--or--later-lime" alt="License: GPL-3.0-or-later">
</p>

Maglev Desktop is a native Windows desktop app written in Rust (egui/eframe drawn with wgpu on Direct3D 12, Tokio engine, librqbit torrent core, WebView2 browser), inspired by the Android app [Maglev](https://github.com/Kaos599/Maglev) by Kaos599.

Two jobs are deliberately delegated to bundled external tools rather than written in Rust: site video extraction uses `yt-dlp.exe`, and merging separate video/audio streams uses `ffmpeg.exe` (both in `resources\bin`). See [External components and licenses](#external-components-and-licenses).

---

## Screenshots

![Maglev Desktop home screen with an active download](docs/screenshots/home.png)

| Built-in browser | Torrent search |
| :---: | :---: |
| [![Built-in browser showing a Wikipedia article with ad blocking enabled](docs/screenshots/browser.png)](docs/screenshots/browser.png) | [![Torrent search results across multiple public sources](docs/screenshots/torrents.png)](docs/screenshots/torrents.png) |
| **Download queue** | **Settings** |
| [![Download queue with an active download](docs/screenshots/downloads.png)](docs/screenshots/downloads.png) | [![Settings for theme, accent, font style, download folder and connections](docs/screenshots/settings.png)](docs/screenshots/settings.png) |
| **Feeds** | **Subtitles** |
| [![RSS and Atom feeds page](docs/screenshots/feeds.png)](docs/screenshots/feeds.png) | [![Subtitle search page](docs/screenshots/subtitles.png)](docs/screenshots/subtitles.png) |

---

## What it does

- **Videos with a quality picker** — paste a YouTube, Instagram, X, TikTok, Dailymotion, Vimeo, SoundCloud or other supported link. Maglev lists the available qualities and audio-only options first, then downloads the one you pick. Separate video and audio streams are merged automatically.
- **Regular web files** — direct links download with multipart connections, pause/resume, progress, speed and ETA. A `.part` file and sidecar let a paused or interrupted download continue where it stopped, even after a restart.
- **Torrents and magnets** — paste a magnet link, open a `.torrent` file, drop one on the window, or pass it on the command line. Includes DHT, trackers, peer count and optional seeding when a download finishes.
- **Multi-source torrent search** — searches The Pirate Bay, Nyaa, YTS, Torrents-CSV, BitSearch and EZTV at the same time. One source being slow or down never hides the others; results show size, seeders/leechers, age and source, with Get and copy-magnet actions.
- **RSS / Atom feeds** — follow podcasts, shows and news feeds. Maglev checks them while open (every 15 minutes by default), shows a list of episodes, and can auto-download new episodes. Direct media enclosures start immediately; page links go through the video resolver. Per-feed keyword filters, pause and manual episode download are included.
- **Subtitles for saved videos** — pick a downloaded video (or type a release name) and search Gestdown, Subtitle Cat and OpenSubtitles together. Downloaded subtitles are saved beside the video as `<video name>.<lang>.<ext>`. Gestdown and Subtitle Cat need no account; OpenSubtitles works with an optional API key.
- **Built-in ad-blocking browser** — a WebView2 browser tab inside the app. Network and cosmetic filtering uses uBlock Origin filter lists (bundled offline, refreshable), the blocked-request counter is visible in the sidebar, and the browser sniffs page media so you can **Save this video** with one click. Sites can be allowlisted so blocking pauses there.
- **A clean download queue** — active, paused, queued, finished and failed downloads in one place, with pause/resume, remove (optionally deleting files), pause all/resume all, filters, search and an open-folder action.
- **Offline-capable core** — development, direct files, torrents, feeds, the queue and the browser's filter lists all work without an account or a cloud service. Site video extraction and torrent search need the internet, obviously.
- **Free and open source** — GPL-3.0-or-later, no ads, no telemetry, no accounts.

### Look and feel

A dark, flat, single-window layout: a left workspace sidebar, one task per screen, one accent colour (five to choose from), three bundled font styles (Inter, Space Mono, Silkscreen), and status that never relies on colour alone (labels and icons are always present too). The interface uses the bundled fonts offline and sizes itself to the monitor's DPI.

---

## Installing the app

### Installer (recommended)

Download **[Maglev-Desktop-Setup-0.1.0.exe](https://github.com/studycore345-cloud/maglev-desktop/releases/latest/download/Maglev-Desktop-Setup-0.1.0.exe)** (about 79 MB) from the [latest release](https://github.com/studycore345-cloud/maglev-desktop/releases) and run it. Follow the wizard (Welcome → License → optional tasks → Install → Finish).

- **Per-user install, no administrator prompt:** files go to `%LOCALAPPDATA%\Programs\Maglev Desktop` (about 242 MB installed, including the bundled `yt-dlp` and `ffmpeg`). Administrators can pass `/ALLUSERS` for a machine-wide install.
- **Start menu and Windows Search:** the installer creates a **Maglev Desktop** shortcut in the Start menu and registers the program under App Paths. It appears in the Start menu app list, in Windows Search for "Maglev", in `Win+R` (type `maglev-desktop`), and in Task Manager / Explorer with its own icon and version information.
- **Optional tasks** (both off by default): a Desktop shortcut, and *Open magnet links with Maglev Desktop* (registers `magnet:` for the current user; uninstalling restores the previous handler).
- **Uninstall:** Settings → Apps → Installed apps → Maglev Desktop → Uninstall, or `unins000.exe` in the install folder. The uninstaller removes the program, shortcut, App Paths entry and (if chosen) the magnet handler. Settings in `%APPDATA%\MaglevDesktop` and browser data in `%LOCALAPPDATA%\MaglevDesktop` are kept; delete those folders by hand if you want a clean slate.
- **Silent install / uninstall:** `Maglev-Desktop-Setup-0.1.0.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART` and `unins000.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART`.
- **Not code-signed:** there is no code-signing certificate, so Windows SmartScreen may show "Windows protected your PC" the first time the installer or the app is run. Choose **More info → Run anyway**. The installer itself is built with Inno Setup 7.1.1.

### Portable release folder

```
dist\Maglev Desktop\
  maglev-desktop.exe       (about 21 MB, icon and version info embedded)
  WebView2Loader.dll
  resources\bin\           yt-dlp.exe, ffmpeg.exe, ffprobe.exe + FFmpeg DLLs
  resources\filters\       bundled uBlock Origin filter lists
  LICENSE
  README.md
  THIRD_PARTY.md
```

Run `maglev-desktop.exe`. No installation is needed; the folder is portable (about 238 MB). Download the portable ZIP from the [latest release](https://github.com/studycore345-cloud/maglev-desktop/releases/latest/download/Maglev-Desktop-0.1.0-windows-x64.zip) (about 109 MB), or build it locally with `scripts\stage-dist.ps1` (`dist\Maglev-Desktop-0.1.0-windows-x64.zip`).

**Windows requirements**

- Windows 10 or 11, 64-bit, with **Direct3D 12** (any graphics driver from the last several years). The interface is drawn with wgpu on Direct3D 12; the OpenGL and Vulkan drivers of older Intel integrated graphics were found to crash during presentation, so Maglev does not use them.
- The **Microsoft Edge WebView2 Runtime** for the built-in Browser tab. It ships with current Windows 10/11 and is available for free from Microsoft ("Evergreen WebView2 Runtime"). The rest of the app runs without it; the Browser page explains what to install if it is missing.
- Internet access for site videos, torrent search and feed/subtitle lookups.

### Building from source

Prerequisites:

1. **Rust** (stable). The app targets Rust 1.88 or newer; it was built and tested with Rust 1.101.
2. **A Windows C toolchain.** The tested setup is the `stable-x86_64-pc-windows-gnu` toolchain with MinGW-w64 (GCC + binutils: `windres` must be on `PATH`). The build script embeds the icon/version resource with `windres` and links the compiled resource object straight into the executable (archiving it with `ar` and `rustc-link-lib=static` did not work with the GNU linker, which left the exe with the generic Windows icon and no version info). The script also copies `WebView2Loader.dll` beside the executable.
3. **The bundled helper programs** must be present in `resources\bin`: `yt-dlp.exe`, `ffmpeg.exe`, `ffprobe.exe` and the FFmpeg shared DLLs. They are not stored in git because of their size; run `powershell -ExecutionPolicy Bypass -File scripts\fetch-resources.ps1` to download them into `resources\bin`. The uBlock Origin filter lists in `resources\filters` are already part of the repository.

Build:

```powershell
# Example environment for the GNU toolchain on Windows
$env:Path = "$env:USERPROFILE\.cargo\bin;<path-to-mingw64>\bin;$env:Path"

cargo test          # 36 unit tests
cargo build --release
```

The executable is `target\release\maglev-desktop.exe`. The build script (`build.rs`) embeds the Maglev icon and the Windows version-information block into the executable, so `windres` must be on `PATH`; it also copies `WebView2Loader.dll` next to the executable. To make a portable folder, copy the executable, `WebView2Loader.dll`, `resources\`, `LICENSE` and `README.md` into one directory.

### Building the release folder, ZIP and installer

Prerequisites: the release build above, plus **Inno Setup 7** (or 6.3+) with `ISCC.exe`. On this machine it was installed per-user with `winget install --id JRSoftware.InnoSetup.7 -e` (the official installer was also tested with `/VERYSILENT /CURRENTUSER`).

```powershell
powershell -ExecutionPolicy Bypass -File scripts\stage-dist.ps1      # dist\Maglev Desktop + portable ZIP
powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1 # stage + compile installer\MaglevDesktop.iss
```

`build-installer.ps1` reads the version from `Cargo.toml`, stages the portable folder (unless `-SkipStage`), compiles `installer\MaglevDesktop.iss` and writes `dist\Maglev-Desktop-Setup-<version>.exe`. The installer script is plain Inno Setup; `SetupIconFile` points at `assets\brand\icon.ico`, so the setup executable, the installed program, the Start menu entry and the uninstall entry all use the Maglev icon.

---

## Using Maglev Desktop

### The sidebar

| Page | What it is for |
| --- | --- |
| **Home** | Paste a link or magnet, or drop a `.torrent` file. A camera/clipboard shortcut and "Downloading now" summary live here too. |
| **Downloads** | The whole queue: active, finished, paused, failed. Filter, search, pause/resume, remove, open file or folder. |
| **Browser** | The built-in browser with ad/tracker blocking and media sniffing. |
| **Torrents** | Search six public torrent sources, or add your own magnet / `.torrent`. |
| **Feeds** | RSS and Atom subscriptions and their episodes. |
| **Subtitles** | Search subtitles for a saved video and save them next to it. |
| **Settings** | Theme, accent, fonts, download folder, connections, concurrency, clipboard watching, ad-block allowlist, OpenSubtitles key, subtitle languages, feed interval and auto-download, torrent seeding, notifications. |

### Downloading a video or file

1. Copy a link (or a magnet).
2. Paste it into **Home** and press **Download** (or press Enter). Dropping a `.torrent` file works anywhere on the Home card.
3. For a video site, a **quality dialog** opens with the available resolutions and audio-only choices. Pick one; the download starts and appears in **Downloads** (and in "Downloading now" on Home).
4. For direct files and magnets the download starts immediately. Use the pause/resume icon and the remove button on each row, or **Pause all / Resume all** at the top of Downloads.

Typical title bar and status labels:

- `Starting…`, `Downloading`, `Paused`, `Queued`, `Processing` (merging/remuxing), `Done`, `Failed`, `Stopped`.
- Cards show size, speed, ETA, connections (or peers for torrents), progress and the error message in plain language when something goes wrong.
- Unknown sizes are shown as `—`, never guessed.

### Video quality picker

Video extraction uses the bundled `yt-dlp.exe`; merging relies on the bundled `ffmpeg.exe`. The picker lists every format group the site offers, newest codecs first, with the best audio-only bitrates at the end. The chosen selector is stored with the download so a paused video job can resume after restarting the app.

**If a site refuses yt-dlp** — for example YouTube's "Sign in to confirm you're not a bot" — Maglev shows the site's message in plain language. Such walls are a cat-and-mouse game between yt-dlp and the sites. Updating `resources\bin\yt-dlp.exe` to a newer release usually helps; DRM-protected streams (Netflix, Spotify, etc.) are not supported.

### Built-in Browser

- Type an address or search text in the toolbar and press Enter. Back, forward, reload, stop, home and "open in system browser" are available.
- Requests matching the filter lists are blocked before they leave the app; cosmetic rules hide leftover placeholders. **Ads blocked: N** in the sidebar counts blocked requests. Add a site to the allowlist in Settings or from the Browser page to except it.
- When a page plays media, the media URL is sniffed and offered in the **Found on this page** strip. **Save this video** hands the URL/title to the download engine (videos go through the quality picker when applicable, direct media starts directly).
- Browsing history (a short local list) and bookmarks stay on this machine. The page webview is a WebView2 control hosted inside the Maglev window; downloads inside the page are not used — use "Save this video" / the Home link box so Maglev manages the download.

### Torrents

- **Search** a title in the Torrents page. Results are merged across the six sources, sorted by seeders, with per-source count chips. Sources that fail or time out are reported individually and do not hide the rest. Click **Get** on a result (or copy its magnet) to add it.
- **Add your own**: paste a magnet into the input and press **+ Add magnet**, or choose a `.torrent` file with **Open .torrent file**. A file dialog and drag-and-drop work as expected. Magnets can also be passed as command-line arguments to the executable.
- Torrents save under the download folder in a `Maglev` subfolder (when using the default folder), keep their own persistence data so sessions resume after a restart, and report peers and speed. If **Seed after done** is enabled in Settings, finished torrents keep seeding; otherwise they stop when complete.
- Removing a torrent asks whether to delete its files too.

### Feeds

1. Open **Feeds**, paste a feed URL and click **+ Add feed**. RSS 2.0 and Atom are supported.
2. Each feed card shows its title, URL, episode count, last check time and error (if any). New episodes are found by comparing stable ids (`guid`, Atom `id`, or the item link).
3. **Check now** checks a single feed; **Check all** checks all of them. The first fetch fills the episode list without downloading old episodes. On later checks, episodes that were not seen before are "new".
4. **Auto-download** must be on both globally and on the feed card. New episodes are then queued automatically; otherwise they are listed for manual download.
5. Expand **Episodes** to download an individual episode. `Only titles containing` filters by comma-separated keywords.
6. Media enclosures (podcast MP3s, direct MP4s) are downloaded directly with the HTTP engine; page links go through the video resolver so site videos are grabbed at the best non-audio quality.

### Subtitles

1. Open **Subtitles**, pick a saved video (the picker lists finished video, audio and qualifying file downloads) and click **Find subtitles**.
2. Maglev parses the release name into a title/season/episode and queries Gestdown, Subtitle Cat and OpenSubtitles in parallel. Results show provider, language, release name, downloads and format; failures of one provider never hide the others.
3. Click **Save** on a result. The subtitle is validated and written next to the video as `<video name>.<lang>.<ext>` (for example `Sintel.en.srt`). If a file with that name already exists, a numbered name such as `Sintel.en (1).srt` is used so nothing is overwritten. The exact path is shown in the success banner and can be opened; the video's card and download row then show "subtitle saved".
4. Choose preferred languages in Settings (comma-separated codes, e.g. `en, es`). OpenSubtitles needs a free API key entered in Settings; when no key is set, its card explains that instead of failing silently, and the other two providers still work.

### Settings and data locations

| Data | Location |
| --- | --- |
| Settings, download list, feeds | `%APPDATA%\MaglevDesktop\state.json` |
| Partial downloads (`.part` + sidecar) | `%LOCALAPPDATA%\MaglevDesktop\parts\` |
| Torrent session data / resume data | `%LOCALAPPDATA%\MaglevDesktop\torrents-state\` and `torrents\` |
| Filter cache, browser webview data, logs | `%LOCALAPPDATA%\MaglevDesktop\cache\`, `webview\`, `logs\` |
| Default download folder | `%USERPROFILE%\Downloads\Maglev\` |

State is written atomically with retries so a crash or full disk does not leave a half-written `state.json`; if the directory cannot be replaced, Maglev falls back to an in-place write.

If the clipboard watcher sees a new link copied while the app is open, the Home link box is updated (and the link is not downloaded until you confirm).

### Command line

```
maglev-desktop.exe <url-or-magnet> [more...]
```

Each argument is added as a download on startup. URLs that look like videos go through the quality picker; magnets and files start immediately.

---

## Architecture (short tour)

```
src/
  main.rs            Windows entry point, DPI-aware initial window size
  app.rs             App state, navigation, modal quality picker, action handling
  app/home.rs        Home page and active download cards
  app/pages.rs       Downloads, Torrents, Feeds, Subtitles pages
  app/settings.rs    Settings page
  app/widgets.rs     Shared drawing: icons, buttons, inputs, toggles, progress
  theme.rs           Palette, accents, fonts, widget visuals
  engine.rs          Tokio engine: job state machine, queueing, feeds, subtitles, persistence
  download/http.rs   Multipart resumable HTTP engine (ranges, chunked/unknown length, stall detection)
  download/video.rs  yt-dlp / ffmpeg runner and error translation
  torrent.rs         librqbit session, magnet/.torrent adding, pause/remove, progress snapshots
  search.rs          Six torrent-source clients + parsers (independent failures)
  feeds.rs           RSS/Atom parsing, dedupe, keyword filter, enclosure targeting
  subtitles.rs       Release-name parsing and Gestdown / Subtitle Cat / OpenSubtitles clients
  browser.rs         WebView2 host: navigation, request blocking, cosmetic CSS, media sniffing, bridge
  adblock.rs         adblock-rust engine + list loading/refresh + allowlist
  store.rs           Paths, state load/save, bundled tool lookup, logs/cache
  models.rs          Persisted and UI-facing data types
```

**Design notes**

- The GUI runs on the main thread and never blocks on network or disk inside a frame; the engine lives on a Tokio runtime and wakes the UI when state changes.
- HTTP downloads use `Range` requests when the server supports them, fall back to a single stream for servers without ranges, and treat a silent connection (no bytes for 30 seconds) as stalled. Metadata probes time out after 25 seconds with a readable message.
- Pause stops active connections but keeps the `.part` file and sidecar; resume continues from the bytes already on disk. A download that was active when the app closed is queued to resume on the next start.
- The video helper prints machine-readable progress markers (`MGPROGRESS`, `MGFINAL`) that the engine parses for progress, stage and final path, so the UI does not screen-scrape.
- The browser attaches to WebView2's request pipeline for network blocking, injects cosmetic CSS and a tiny sniffer for media elements, and communicates with the engine through a small in-process bridge. Because the WebView is a native child window that keeps keyboard focus after a page loads, clicking the egui address bar explicitly hands Windows focus back to the main window (and hiding the WebView hands it back again), so typing goes to the address bar and not into the page.
- The interface is rendered by wgpu on Direct3D 12 (eframe's `wgpu` backend, with the backend pinned to DX12). Maglev originally used eframe's OpenGL (`glow`) backend; on the development laptop (Intel HD 620, driver 31.0.101.2130) that crashed repeatedly inside Intel's `ig9icd64.dll` while presenting frames, and wgpu's default backend order then picked Vulkan and crashed inside `igvk64.dll`. Direct3D 12 has been stable on the same machine.

---

## Verification status

What was exercised on the build machine (Windows 11 x64, Intel HD 620 integrated graphics, Rust 1.101 GNU toolchain). Items marked *final build* were run through the UI on the Direct3D 12 (wgpu) build; the others were verified on the earlier OpenGL build of the same source, whose engines are unchanged apart from the fix noted below.

- **Unit tests:** `cargo test` — 36 passing tests covering magnet/link recognition, HTTP range/plan/merge helpers, single-stream (no-Range) completion, torrent-source HTML/JSON parsers, feed parsing/dedupe/merge/enclosures, subtitle release parsing, ad-block rules and browser address/media classification.
- **Rendering stability (final build):** both the debug and release builds of the Direct3D 12 version were launched and rendered on the test laptop. The earlier OpenGL (`glow`) build crashed in Intel's `ig9icd64.dll`, and the first wgpu run (default backend order, which chose Vulkan) crashed in `igvk64.dll`; pinning wgpu to DX12 has been stable.
- **Executable metadata and icon (final build):** `maglev-desktop.exe` carries the Maglev icon (16–256 px) and version block (ProductName "Maglev Desktop", FileVersion 0.1.0.0, publisher, GPL notice); the Windows taskbar/title-bar icon and Explorer icon come from that resource. This was broken before: the resource object had been put in a static archive the GNU linker never pulled in, so the exe only had the default manifest.
- **Installer (final build):** `Maglev-Desktop-Setup-0.1.0.exe` (Inno Setup 7.1.1, 78.7 MB) was installed silently on the test machine: 21 files (241.8 MB) in `%LOCALAPPDATA%\Programs\Maglev Desktop`, a "Maglev Desktop" Start menu shortcut, an App Paths entry, and an Uninstall registry entry with icon. `Get-StartApps` listed "Maglev Desktop" (the same list Windows Start and Search use), and the installed app launched to the welcome screen. The uninstaller silently removed the folder, shortcut, App Paths key and Uninstall entry; `Get-StartApps` no longer listed it afterwards. The optional Desktop-icon and magnet-handler tasks were not exercised.
- **Real HTTP downloads:** multipart download of a 16 MiB local test file with 8 connections (SHA-256 matched), a non-range chunked file, and a slow file paused mid-transfer, resumed and finished byte-exact with `.part` + sidecar cleaned up on completion.
- **RSS feeds, auto-download and manual episodes (final build, through the UI):** a local RSS feed (4-item history) pointed at a deliberately range-less media server. On launch with that feed subscribed and auto-download on, the feed sweep found 3 new episodes and auto-downloaded `ep1.mp3`, `ep2.mp4` and `ep3.mp3` to completion (48,000 / 49,000 / 48,007 bytes). Pressing **Check now** fetched the feed again, found a 4th item and auto-downloaded `ep4.mp3` (48,013 bytes) to completion. Typing a feed address into **+ Add feed** added a second card ("4 episodes · 0 saved"); its per-episode **Download** buttons fetched an MP3 and an MP4 enclosure, keeping existing files and writing numbered copies (`ep1 (1).mp3`, `ep2 (1).mp4`). Episode rows changed from Download to Saved ✓. This pass caught a real bug: the single-stream path used for servers without Range support never recorded its bytes as progress, so such downloads finished but were reported as truncated; it is fixed and covered by the `plain_stream_counts_bytes_and_finishes_the_segment` test, and the runs above were made with the fix.
- **Subtitles (final build, through the UI):** a saved `Sintel.mp4` was searched. Gestdown returned 0 results, Subtitle Cat returned 2 English SRT results, and OpenSubtitles showed "unavailable — add a free OpenSubtitles API key". Saving the first result wrote `Sintel.en (1).srt` (1,720 bytes) beside the video without overwriting the existing `Sintel.en.srt`; the success banner, the result row ("Saved") and the video card ("subtitle saved") all updated.
- **Built-in Browser (final build, through the UI):** WebView2 started, the address bar navigated to a local test page with a `<video>` element, the page rendered inside the tab, the **Found on this page** strip listed the stream, and its button queued a browser-origin download that finished as `Cool File.bin` (1,048,576 bytes on disk, matching the served size). On the earlier build, loading youtube.com in the tab made the sidebar counter climb (15 requests blocked on that load). The final pass caught a focus bug: once the WebView held keyboard focus, clicking the app's address bar left focus in the page, so typing went into the web page. The address bar now takes Windows focus explicitly, and hiding the WebView hands focus back to the app. In-page playback and "Save this video" on a real video site were not verified end-to-end (see YouTube below).
- **Real video flow:** a Dailymotion link resolved through yt-dlp, the quality dialog listed the formats, and the chosen 720p-class MP4 (480p in the picker) was downloaded and merged with H.264 + AAC streams of the expected size.
- **Real torrent:** the Sintel public-domain magnet downloaded through librqbit (DHT + trackers) to 129,302,391 bytes, persisted in `state.json`, resumed and was recognized as finished after a relaunch. On the final build the Downloads page shows it with "subtitle saved".
- **Real torrent search:** a multi-source query ("gta v") returned 50 merged results (The Pirate Bay 35, Torrents-CSV 15); BitSearch said it did not answer and the remaining sources were still shown. The Torrents empty state, own-magnet input and "Open .torrent file" button were also exercised.
- **YouTube / Vimeo:** not verified end-to-end from the test network because yt-dlp hits "Sign in to confirm you're not a bot" / login walls there; Dailymotion was used for the real video test. Updating `resources\bin\yt-dlp.exe` and using a network the site accepts uses the same pipeline. DRM-protected streams (Netflix, Spotify, …) are not supported.
- **Not covered:** DRM playback, seed-after-done over a long session, OpenSubtitles with a real API key, Windows display scaling other than 100% (the window is DPI-aware but only 100% was exercised), and keyboard-only/screen-reader operation.

---

## External components and licenses

Maglev Desktop's own interface, download engine, torrent/search/feed/subtitle logic and browser integration are written in Rust. A few jobs are deliberately delegated to well-established external tools, which are bundled in `resources\bin`:

| Component | Role | License / notes |
| --- | --- | --- |
| [yt-dlp](https://github.com/yt-dlp/yt-dlp) | Site video extraction | Unlicense (public domain). Separate executable; not written in Rust. Update `resources\bin\yt-dlp.exe` to pick up site fixes. |
| [FFmpeg](https://ffmpeg.org/) (BtbN `win64-gpl-shared` build) | Merging video + audio, audio extraction, remuxing | GPL v3 for this build. Separate executables and DLLs. If you redistribute the bundle, comply with FFmpeg's GPL and include its license/source offer. |
| Microsoft Edge WebView2 Runtime | Rendering the built-in Browser | Provided by Microsoft under its own terms; not bundled here. |
| [uBlock Origin filter lists](https://github.com/gorhill/uBlock) | Ad/tracker rules | GPL-3.0 / CC-BY-SA per file; bundled under `resources\filters`. |
| Inter, Space Mono, Silkscreen fonts | UI typography | SIL Open Font License 1.1; license files under `assets\fonts`. |

Rust crate dependencies are listed in `Cargo.toml` / `Cargo.lock` and retain their respective licenses (MIT, Apache-2.0, BSD, MPL-2.0, GPL-3.0, etc.). `THIRD_PARTY.md` has the component-level summary.

## Credits and license

Maglev Desktop is licensed under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`). See `LICENSE`.

It is a Windows reimagining of **[Maglev](https://github.com/Kaos599/Maglev)** for Android by **Kaos599** and contributors. The feature set, visual language and several provider parsers were ported from or inspired by that project; thanks to its authors. This project is not affiliated with or endorsed by the original Maglev project or by any site whose content it can download.

Please respect copyright and the terms of service of the sites you use. Maglev is a tool for downloading content you are allowed to save, including your own uploads, public-domain and Creative Commons media.
