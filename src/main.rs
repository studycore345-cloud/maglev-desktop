// Maglev Desktop: Maglev for Windows.
// Copyright (C) 2026 Maglev Desktop contributors. Licensed under GPL-3.0-or-later.
// Inspired by Maglev for Android by Kaos599 (https://github.com/Kaos599/Maglev).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adblock;
mod app;
mod browser;
mod clipboard;
mod download;
mod engine;
mod feeds;
mod models;
mod search;
mod store;
mod subtitles;
mod theme;
mod torrent;

use adblock::AdBlockRuntime;
use app::MaglevApp;
use engine::Engine;

/// Default window size in logical points, kept inside the primary monitor so a scaled
/// display (125%, 150%, ...) does not push the bottom of the window off the screen.
fn initial_inner_size() -> [f32; 2] {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let scale = GetDpiForSystem() as f32 / 96.0;
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN) as f32, GetSystemMetrics(SM_CYSCREEN) as f32);
            if scale > 0.0 && sw > 0.0 && sh > 0.0 {
                let logical_w = sw / scale;
                let logical_h = sh / scale;
                // Leave room for the title bar and the taskbar.
                let w = 1200.0_f32.min(logical_w - 80.0).max(980.0_f32.min(logical_w));
                let h = 820.0_f32.min(logical_h - 120.0).max(660.0_f32.min(logical_h));
                return [w, h];
            }
        }
    }
    [1200.0, 820.0]
}

fn main() -> eframe::Result<()> {
    let persisted = store::load_state();
    let adblock = AdBlockRuntime::new(persisted.settings.adblock_enabled, &persisted.settings.adblock_allowlist);
    let engine = Engine::new(persisted, adblock);

    // Links or .torrent paths passed on the command line start downloading right away.
    let startup: Vec<String> = std::env::args().skip(1).filter(|a| !a.trim().is_empty()).collect();

    // Direct3D 12 only. wgpu's default backend list tries Vulkan first on Windows, and the
    // Vulkan and OpenGL drivers that ship for older Intel integrated GPUs (for example the
    // HD 620 with driver 31.0.101.2130) can crash with an access violation while presenting
    // frames. Direct3D 12 is the stable path on those machines.
    let mut wgpu_setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    wgpu_setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Maglev Desktop")
            .with_app_id("MaglevDesktop")
            .with_inner_size(initial_inner_size())
            .with_min_inner_size([980.0, 660.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration {
            wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(wgpu_setup),
            ..Default::default()
        },
        ..Default::default()
    };

    let engine_for_app = engine.clone();
    eframe::run_native(
        "Maglev Desktop",
        options,
        Box::new(move |cc| Ok(Box::new(MaglevApp::new(cc, engine_for_app.clone(), startup)) as Box<dyn eframe::App>)),
    )
}
