use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    static_webview2_loader_on_windows_gnu();
    // 生成应用命令权限：前端（http://127.0.0.1:*）调用桌面命令需要
    // capability 中对应的 `allow-desktop-*` 权限。
    let attrs = tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "desktop_close_action",
            "desktop_save_export",
            "desktop_set_theme",
        ]),
    );
    tauri_build::try_build(attrs).expect("failed to run tauri-build");
}

/// `webview2-com-sys` links `WebView2Loader.dll` dynamically on GNU targets,
/// while MSVC targets use the static `WebView2LoaderStatic.lib`.  For
/// x86_64-pc-windows-gnu we redirect `-lWebView2Loader.dll` to a generated
/// linker script that combines the static library with small MSVC runtime
/// compatibility shims.  The final executable then has no DLL dependency.
fn static_webview2_loader_on_windows_gnu() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    if target_os != "windows" || target_env != "gnu" || target_arch != "x86_64" {
        return;
    }

    println!("cargo:rerun-if-changed=win-shims/webview2_loader_shim.c");
    println!("cargo:rerun-if-changed=win-shims/webview2_loader_shim.S");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let Some(static_lib) = find_webview2_static_lib(&out_dir) else {
        println!(
            "cargo:warning=未找到 WebView2LoaderStatic.lib；Windows GNU 版本将保持动态链接 WebView2Loader.dll"
        );
        return;
    };

    let shim_dir = out_dir.join("webview2-static-shims");
    fs::create_dir_all(&shim_dir).expect("create webview2 shim dir");
    cc::Build::new()
        .files([
            Path::new("win-shims/webview2_loader_shim.c"),
            Path::new("win-shims/webview2_loader_shim.S"),
        ])
        .flag_if_supported("-fno-stack-protector")
        .flag_if_supported("-O2")
        .out_dir(&shim_dir)
        .cargo_metadata(false)
        .compile("webview2_loader_shim");

    let shim_archive = shim_dir.join("libwebview2_loader_shim.a");
    let script = format!(
        "GROUP ( \"{}\" \"{}\" -lkernel32 -ladvapi32 -lole32 -loleaut32 -luuid -lversion -lshlwapi -luser32 -lshell32 -lrpcrt4 -lsynchronization )\n",
        shim_archive.display(),
        static_lib.display()
    );
    // GNU ld prefers lib<name>.a over <name>.lib, so this file wins over the
    // WebView2Loader.dll.lib import library still present in the -L path list.
    fs::write(shim_dir.join("libWebView2Loader.dll.a"), script)
        .expect("write WebView2Loader linker script");

    // Must be a `rustc-link-search` so it joins the `-L` list; a `-L` passed
    // through `link-arg` lands after webview2-com-sys's own `-L .../out/x64`
    // and the original import library would win the search.
    println!(
        "cargo:rustc-link-search=native={}",
        shim_dir.display()
    );
}

fn find_webview2_static_lib(out_dir: &Path) -> Option<PathBuf> {
    // Cargo places build script outputs under <target>/<profile>/build/.
    for ancestor in out_dir.ancestors() {
        if ancestor.file_name().is_some_and(|name| name == "build") {
            // Newer cargo layout: build/webview2-com-sys/<hash>/out/x64/...
            if let Ok(entries) = fs::read_dir(ancestor) {
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    if !name.starts_with("webview2-com-sys") {
                        continue;
                    }
                    let dir = entry.path();
                    if let Some(found) = find_in_out_dir(&dir.join("out"), 0) {
                        return Some(found);
                    }
                    if let Ok(sub_entries) = fs::read_dir(&dir) {
                        for sub in sub_entries.flatten() {
                            if let Some(found) = find_in_out_dir(&sub.path().join("out"), 0) {
                                return Some(found);
                            }
                        }
                    }
                }
            }
            break;
        }
    }

    // Fallback for older cargo layouts or unusual target dirs: the crate
    // source tree in the cargo registry also contains x64/WebView2LoaderStatic.lib.
    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cargo")))?;
    let src_dir = cargo_home.join("registry").join("src");
    for registry in fs::read_dir(src_dir).ok()?.flatten() {
        let Ok(crates) = fs::read_dir(registry.path()) else {
            continue;
        };
        for krate in crates.flatten() {
            let name = krate.file_name();
            if name.to_string_lossy().starts_with("webview2-com-sys-") {
                let candidate = krate.path().join("x64").join("WebView2LoaderStatic.lib");
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn find_in_out_dir(out_dir: &Path, depth: u8) -> Option<PathBuf> {
    let candidate = out_dir.join("x64").join("WebView2LoaderStatic.lib");
    if candidate.is_file() {
        return Some(candidate);
    }
    if depth >= 2 {
        return None;
    }
    let entries = fs::read_dir(out_dir).ok()?;
    for entry in entries.flatten() {
        if entry.path().is_dir() {
            if let Some(found) = find_in_out_dir(&entry.path(), depth + 1) {
                return Some(found);
            }
        }
    }
    None
}
