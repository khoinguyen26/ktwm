//! Writes a `.res` file for each executable and links it in (`src/res.rs`): `assets/ktwm.ico` as
//! icon group 1 (`docs/design/tray.md` › The app icon), which Explorer, Task Manager and
//! shortcuts show and the tray icon loads, and version information (`docs/design/release.md` ›
//! Version info), which names the process in Task Manager and fills the file's Properties. The
//! `.res` files are written here, without `rc.exe`, and the MSVC linker takes them as inputs.

#[path = "src/res.rs"]
mod res;

use std::path::PathBuf;

const ICON: &str = "assets/ktwm.ico";
const LICENSE: &str = "LICENSE";
/// Each executable and the description Task Manager shows for it.
const BINARIES: [(&str, &str); 2] = [("ktwm", "ktwm"), ("ktwm-cli", "ktwm command line")];

fn main() {
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed={LICENSE}");
    println!("cargo:rerun-if-changed=src/res.rs");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }
    let ico = std::fs::read(ICON).unwrap_or_else(|e| panic!("{ICON}: {e}"));
    let icon = res::ico_to_res(&ico).unwrap_or_else(|e| panic!("{ICON}: {e}"));
    let license = std::fs::read_to_string(LICENSE).unwrap_or_else(|e| panic!("{LICENSE}: {e}"));
    let copyright = license
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("Copyright"))
        .unwrap_or_else(|| panic!("{LICENSE}: no Copyright line"));
    let version = env!("CARGO_PKG_VERSION");
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    for (bin, description) in BINARIES {
        let file_name = format!("{bin}.exe");
        let info = res::VersionInfo {
            version,
            description,
            file_name: &file_name,
            copyright,
        };
        let mut bytes = icon.clone();
        bytes.extend(res::version_res(&info).unwrap_or_else(|e| panic!("{bin}: {e}")));
        let out = out_dir.join(format!("{bin}.res"));
        std::fs::write(&out, bytes).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
        println!("cargo:rustc-link-arg-bin={bin}={}", out.display());
    }
}
