//! The config file (`docs/configuration.md`): where it is, reading it, and saving the rules
//! window's edits (`docs/design/rules-window.md` › The file). Plain file I/O, no Win32, so it
//! lives outside `win32`.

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

/// The file's text as it is now: empty when there is no file.
pub fn read(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Replaces the file with `text` in one step: written next to it as `config.toml.tmp`, then
/// renamed over it, so a crash leaves the old file or the new one, never half of one. Creates the
/// folder when it is missing.
pub fn save(path: &Path, text: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder).map_err(fail)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, text).map_err(fail)?;
    std::fs::rename(&temporary, path).map_err(|e| {
        let _left = std::fs::remove_file(&temporary);
        fail(e)
    })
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
    use super::{count, load, read, save};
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
    fn saving_creates_the_folder_replaces_the_file_and_leaves_no_temporary() {
        let dir = folder("save");
        let path = dir.join("ktwm").join("config.toml");
        assert_eq!(read(&path), Ok(String::new()), "no file reads as empty");
        assert_eq!(save(&path, "version = 1\n"), Ok(()));
        assert_eq!(save(&path, "version = 1\n# two\n"), Ok(()));
        assert_eq!(read(&path), Ok("version = 1\n# two\n".into()));
        let names: Vec<String> = std::fs::read_dir(dir.join("ktwm"))
            .unwrap_or_else(|e| panic!("{e}"))
            .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect::<Result<_, _>>()
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(names, vec!["config.toml".to_owned()]);
    }

    #[test]
    fn counts_read_naturally() {
        assert_eq!(count(&Rules::NONE), "0 app rules");
        let one = Rules::parse("version = 1\n[[rules]]\nexe = \"a.exe\"\nfloat = true\n");
        assert_eq!(one.map(|r| count(&r)), Ok("1 app rule".into()));
    }
}
