//! Puts `assets/ktwm.ico` into both executables as icon group 1 (`docs/design/tray.md` › The app
//! icon): Explorer, Task Manager and shortcuts show it, and the tray icon loads it. The `.res`
//! file is written here, without `rc.exe`, and the MSVC linker takes it as an input.

#[path = "src/icon_res.rs"]
mod icon_res;

use std::path::PathBuf;

const ICON: &str = "assets/ktwm.ico";

fn main() {
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=src/icon_res.rs");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }
    let ico = std::fs::read(ICON).unwrap_or_else(|e| panic!("{ICON}: {e}"));
    let res = icon_res::ico_to_res(&ico).unwrap_or_else(|e| panic!("{ICON}: {e}"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default()).join("ktwm.res");
    std::fs::write(&out, res).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
