//! Embeds the application icon and version information into the Windows executable.
//!
//! We drive `windres` ourselves (instead of going through `winresource`) because the project
//! path can contain spaces, which breaks the `-I<manifest dir>` argument that `winresource`
//! hands to the preprocessor. Running from the output directory with relative file names
//! works regardless of where the project lives.

fn main() {
    println!("cargo:rerun-if-changed=assets/brand/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");

    #[cfg(target_os = "windows")]
    windows_resource();
}

#[cfg(target_os = "windows")]
fn windows_resource() {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let icon = manifest.join("assets").join("brand").join("icon.ico");

    if fs::copy(&icon, out_dir.join("app_icon.ico")).is_err() {
        println!("cargo:warning=Could not stage the application icon; the exe will use the default icon.");
        return;
    }

    let rc = r#"#pragma code_page(65001)
1 VERSIONINFO
FILEVERSION 0, 1, 0, 0
PRODUCTVERSION 0, 1, 0, 0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
FILEFLAGSMASK 0x3f
FILEFLAGS 0x0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Maglev Desktop contributors"
      VALUE "FileDescription", "Maglev Desktop - one place for every link"
      VALUE "FileVersion", "0.1.0.0"
      VALUE "LegalCopyright", "GPL-3.0-or-later. Inspired by Maglev by Kaos599."
      VALUE "OriginalFilename", "maglev-desktop.exe"
      VALUE "ProductName", "Maglev Desktop"
      VALUE "ProductVersion", "0.1.0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
1 ICON "app_icon.ico"
"#;
    if fs::write(out_dir.join("app_res.rc"), rc).is_err() {
        println!("cargo:warning=Could not write the resource script.");
        return;
    }

    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target = match arch.as_str() {
        "x86_64" => Some("pe-x86-64"),
        "x86" => Some("pe-i386"),
        _ => None,
    };

    let mut windres = Command::new("windres");
    windres.current_dir(&out_dir);
    if let Some(t) = target {
        windres.arg("--target").arg(t);
    }
    windres.arg("app_res.rc").arg("app_res.o");
    let compiled = match windres.output() {
        Ok(o) if o.status.success() => true,
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr);
            println!("cargo:warning=windres could not compile the Windows resources: {}", err.trim());
            false
        }
        Err(e) => {
            println!("cargo:warning=windres was not found ({e}); the exe will use the default icon.");
            false
        }
    };
    if !compiled {
        return;
    }

    // Pass the compiled resource object straight to the linker. Archiving it into a static
    // library and using `rustc-link-lib=static` does not work with the GNU toolchain: archive
    // members are only pulled in when they resolve an undefined symbol, and a resource object
    // defines none. The exe used to ship without the icon and version block because of that.
    let obj = out_dir.join("app_res.o");
    if obj.is_file() {
        println!("cargo:rustc-link-arg={}", obj.display());
    } else {
        println!("cargo:warning=The Windows resource object is missing; the exe will use the default icon.");
    }

    // The GNU toolchain links WebView2Loader.dll dynamically, so it has to sit next to the
    // built exe. Copy it out of the webview2-com-sys build output (which cargo has already
    // produced by the time this script runs) into the profile folder.
    let arch_dir = match arch.as_str() {
        "x86_64" => Some("x64"),
        "x86" => Some("x86"),
        "aarch64" => Some("arm64"),
        _ => None,
    };
    // Cargo's layout has changed over releases (`target/debug/build/<crate>-<hash>/out` vs
    // `target/debug/build/<crate>/<hash>/out`), so locate the profile folder by name instead
    // of counting ancestors.
    let profile_dir = out_dir.ancestors().find(|p| {
        matches!(p.file_name().and_then(|n| n.to_str()), Some("debug") | Some("release"))
            && p.parent().and_then(|pp| pp.file_name()).map(|n| n == "target").unwrap_or(false)
    });
    if let (Some(arch_dir), Some(profile_dir)) = (arch_dir, profile_dir) {
        let build_root = profile_dir.join("build");
        if let Ok(entries) = fs::read_dir(&build_root) {
            'search: for entry in entries.flatten().filter(|e| {
                e.file_name().to_string_lossy().starts_with("webview2-com-sys")
            }) {
                // Cargo uses `build/<crate>/<hash>/out`; older layouts flatten the crate name.
                let mut candidates = vec![entry.path().join("out")];
                if let Ok(inner) = fs::read_dir(entry.path()) {
                    candidates.extend(inner.flatten().map(|e| e.path().join("out")));
                }
                for out in candidates {
                    let dll = out.join(arch_dir).join("WebView2Loader.dll");
                    if dll.is_file() && fs::copy(&dll, profile_dir.join("WebView2Loader.dll")).is_ok() {
                        break 'search;
                    }
                }
            }
        }
    }
}
