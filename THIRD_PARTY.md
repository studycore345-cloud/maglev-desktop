# Third-party components

Maglev Desktop itself is licensed under GPL-3.0-or-later (see `LICENSE`). It uses, bundles or links against the following third-party software and data.

## Bundled helpers (`resources\bin`)

| Component | Version / build | License | Notes |
| --- | --- | --- | --- |
| yt-dlp | 2026.12.12 (`yt-dlp.exe`) | Unlicense | Site extractor invoked as a separate process. Update by replacing `resources\bin\yt-dlp.exe` with a newer official release. |
| FFmpeg | BtbN `ffmpeg-master-latest-win64-gpl-shared` build, N-130976-g4bb3912254-20261227 (`ffmpeg.exe`, `ffprobe.exe`, `avcodec-63.dll`, `avdevice-63.dll`, `avfilter-12.dll`, `avformat-63.dll`, `avutil-61.dll`, `swresample-7.dll`, `swscale-10.dll`) | GPL v3 (this build enables `--enable-gpl --enable-version3`) | Invoked as separate processes for merging/remuxing/audio conversion. Source and build scripts: <https://github.com/FFmpeg-Builds/FFmpeg-Builds> and <https://github.com/FFmpeg/FFmpeg>. |
| uBlock Origin filter lists | `ublock-filters.txt`, `ublock-privacy.txt`, `ublock-badware.txt`, `ublock-quick-fixes.txt` | GPL-3.0 / CC-BY-SA as stated in each list | Bundled in `resources\filters` for offline ad/tracker blocking; refreshable from Settings. Upstream: <https://github.com/gorhill/uBlock>. |

When redistributing the portable folder, keep this file and `LICENSE` with it, and comply with FFmpeg's GPL (in particular, provide the corresponding source or a written offer/source link for the FFmpeg build you ship).

## Runtime provided by Windows

- **Microsoft Edge WebView2 Runtime** — required only for the Browser page. It is a Microsoft component and is not included in this repository. <https://developer.microsoft.com/microsoft-edge/webview2/>

## Fonts (`assets\fonts`)

| Font | License | License file |
| --- | --- | --- |
| Inter (variable + static weights) | SIL Open Font License 1.1 | `assets\fonts\OFL-Inter.txt` |
| Space Mono | SIL Open Font License 1.1 | `assets\fonts\OFL-SpaceMono.txt` |
| Silkscreen | SIL Open Font License 1.1 | `assets\fonts\OFL-Silkscreen.txt` |

## Brand assets

`assets\brand` contains the Maglev-inspired app icons used in the window, executable and README. The Maglev name and original Android app belong to its author, Kaos599: <https://github.com/Kaos599/Maglev>.

## Rust crates

The application statically links Rust crates declared in `Cargo.toml` and pinned in `Cargo.lock`. Their licenses (MIT, Apache-2.0, BSD-2/3-Clause, ISC, MPL-2.0, Zlib, Unicode-3.0, GPL-3.0, LGPL-3.0 and others) apply to those crates. Run `cargo metadata` / `cargo license` (or `cargo deny`) on the workspace to generate a complete crate-by-crate notice file if you redistribute binaries. Notable components include:

- eframe / egui / egui-wgpu (MIT OR Apache-2.0), wgpu + naga (MIT OR Apache-2.0), winit (Apache-2.0)
- wry + webview2-com + windows (Apache-2.0 OR MIT)
- Tokio (MIT), reqwest (MIT OR Apache-2.0), rustls (Apache-2.0 OR ISC OR MIT)
- librqbit (Apache-2.0 OR MIT)
- adblock (MPL-2.0), regex (MIT OR Apache-2.0), feed-rs (MIT OR Apache-2.0), rfd (MIT), open (MIT)
