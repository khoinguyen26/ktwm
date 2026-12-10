//! The config file (`docs/configuration.md`): where it is, and reading it. ktwm only reads it;
//! the user writes it. Plain file I/O, no Win32, so it lives outside `win32`.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::engine::Rules;

/// `%APPDATA%\ktwm\config.toml`; `None` if `%APPDATA%` is not set.
#[must_use]
pub fn default_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join("ktwm").join("config.toml"))
}

/// Reads and parses the config file at `path`. `Ok(None)` when there is no such file; `Err`
/// with a message that names the file (and the line) when it cannot be read or is wrong.
pub fn load(path: &Path) -> Result<Option<Rules>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    Rules::parse(&text)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// `3 app rules`, `1 app rule`.
#[must_use]
pub fn count(rules: &Rules) -> String {
    match rules.len() {
        1 => "1 app rule".into(),
        n => format!("{n} app rules"),
    }
}

#[cfg(test)]
mod tests {
    use super::{count, load};
    use crate::engine::Rules;

    /// A fresh, empty folder for one test.
    fn folder(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ktwm-config-test-{name}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        dir
    }

    #[test]
    fn a_missing_file_means_no_rules() {
        let dir = folder("missing");
        assert_eq!(load(&dir.join("config.toml")), Ok(None));
    }

    #[test]
    fn a_file_is_parsed_and_errors_name_it_and_the_line() {
        let dir = folder("errors");
        let path = dir.join("config.toml");
        std::fs::write(
            &path,
            "version = 1\n[[rules]]\nexe = \"a.exe\"\nfloat = true\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(load(&path).map(|r| r.map(|r| r.len())), Ok(Some(1)));
        std::fs::write(&path, "version = 1\nverbose = true\n").unwrap_or_else(|e| panic!("{e}"));
        let error = load(&path).err().unwrap_or_default();
        assert!(
            error.starts_with(&format!("{}: line 2: unknown field", path.display())),
            "{error}"
        );
    }

    #[test]
    fn counts_read_naturally() {
        assert_eq!(count(&Rules::NONE), "0 app rules");
        let one = Rules::parse("version = 1\n[[rules]]\nexe = \"a.exe\"\nfloat = true\n");
        assert_eq!(one.map(|r| count(&r)), Ok("1 app rule".into()));
    }
}
