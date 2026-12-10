//! Flags for running the window manager
//! (`ktwm [--dry-run] [--exit-after SECS] [--config PATH]`).

use std::path::PathBuf;

/// How `ktwm` runs.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RunOptions {
    /// `--dry-run`: print the rects instead of moving windows.
    pub dry_run: bool,
    /// `--exit-after SECS`: quit (restoring windows) after this many seconds.
    pub exit_after: Option<u32>,
    /// `--config PATH`: read this config file instead of `%APPDATA%\ktwm\config.toml`.
    pub config: Option<PathBuf>,
}

/// The value of `--config`: `arg`, the argument after it.
pub fn config_path(arg: Option<&str>) -> Result<PathBuf, String> {
    arg.filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "--config needs the path of a config file".into())
}

impl RunOptions {
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match *arg {
                "--dry-run" => options.dry_run = true,
                "--exit-after" => {
                    let secs = args
                        .next()
                        .and_then(|s| s.parse::<u32>().ok())
                        .filter(|&s| s > 0)
                        .ok_or("--exit-after needs a number of seconds, such as 20")?;
                    options.exit_after = Some(secs);
                }
                "--config" => options.config = Some(config_path(args.next().copied())?),
                other => return Err(format!("unknown argument {other:?}")),
            }
        }
        Ok(options)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::RunOptions;

    #[test]
    fn no_flags_tiles_for_real() {
        assert_eq!(RunOptions::parse(&[]), Ok(RunOptions::default()));
    }

    #[test]
    fn flags_combine() {
        assert_eq!(
            RunOptions::parse(&["--exit-after", "20", "--dry-run"]),
            Ok(RunOptions {
                dry_run: true,
                exit_after: Some(20),
                config: None,
            })
        );
    }

    #[test]
    fn config_takes_a_path() {
        let options = RunOptions::parse(&["--config", "C:\\tmp\\rules.toml", "--dry-run"]);
        assert_eq!(
            options.map(|o| o.config),
            Ok(Some(PathBuf::from("C:\\tmp\\rules.toml")))
        );
        assert!(RunOptions::parse(&["--config"]).is_err());
    }

    #[test]
    fn exit_after_needs_positive_seconds() {
        assert!(RunOptions::parse(&["--exit-after"]).is_err());
        assert!(RunOptions::parse(&["--exit-after", "0"]).is_err());
        assert!(RunOptions::parse(&["--exit-after", "soon"]).is_err());
    }

    #[test]
    fn unknown_flags_are_refused() {
        assert!(RunOptions::parse(&["--apply"]).is_err());
    }
}
