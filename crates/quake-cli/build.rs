// SPDX-License-Identifier: GPL-2.0-or-later
//! Embed the Windows `.ico` resource into `quake-anthology.exe` when building for Windows.
//! No-op on Linux and macOS (which use hicolor PNGs / `.desktop` and `.icns` bundles).

fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/windows/quake-anthology.ico");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_path = manifest_dir
        .join("../../assets/icons/windows/quake-anthology.ico")
        .canonicalize();
    let Ok(ico_path) = ico_path else {
        return;
    };
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc_path = out_dir.join("quake-anthology-icon.rc");
    let res_path = out_dir.join("quake-anthology-icon.res");
    let ico_escaped = ico_path.to_string_lossy().replace('\\', "\\\\");
    if std::fs::write(&rc_path, format!("1 ICON \"{ico_escaped}\"\n")).is_err() {
        return;
    }

    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let compiled = if target_env == "msvc" {
        std::process::Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .is_ok_and(|s| s.success())
            || std::process::Command::new("llvm-rc")
                .args(["/fo"])
                .arg(&res_path)
                .arg(&rc_path)
                .status()
                .is_ok_and(|s| s.success())
    } else {
        let obj_path = out_dir.join("quake-anthology-icon.o");
        let ok = std::process::Command::new("windres")
            .arg(&rc_path)
            .args(["-O", "coff", "-o"])
            .arg(&obj_path)
            .status()
            .is_ok_and(|s| s.success())
            || std::process::Command::new("x86_64-w64-mingw32-windres")
                .arg(&rc_path)
                .args(["-O", "coff", "-o"])
                .arg(&obj_path)
                .status()
                .is_ok_and(|s| s.success());
        if ok {
            println!(
                "cargo:rustc-link-arg-bin=quake-anthology={}",
                obj_path.display()
            );
            return;
        }
        false
    };
    if compiled {
        println!(
            "cargo:rustc-link-arg-bin=quake-anthology={}",
            res_path.display()
        );
    }
}
