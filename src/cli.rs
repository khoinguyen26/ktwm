//! Flags for running the window manager
//! (`ktwm-cli [--dry-run] [--exit-after SECS] [--config PATH]`), and for `ktwm.exe`, which runs
//! it without a console (`ktwm [--exit-after SECS] [--config PATH]`).

use std::path::PathBuf;

/// How `ktwm` and `ktwm-cli` run.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RunOptions {
    /// `--dry-run`: print the rects instead of moving windows.
    pub dry_run: bool,
    /// `--exit-after SECS`: quit (restoring windows) after this many seconds.
    pub exit_after: Option<u32>,
    /// `--config PATH`: read this config file instead of `%APPDATA%\ktwm\config.toml`.
    pub config: Option<PathBuf>,
    /// Run by `ktwm.exe`, without a console: errors the user must act on go to a message box.
    pub windowless: bool,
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

    /// The arguments of `ktwm.exe`. It only runs the window manager: whatever prints (the CLI
    /// commands, `--dry-run`, `--help`) would print to no console, so it is refused with a pointer
    /// to `ktwm-cli.exe`.
    pub fn parse_windowless(args: &[&str]) -> Result<Self, String> {
        let console_only = |what: &str| {
            format!(
                "ktwm.exe runs ktwm without a console, so it cannot show {what}. \
                 Run it with ktwm-cli.exe instead."
            )
        };
        match args.first().copied() {
            Some(command @ ("list" | "config" | "recover")) => {
                return Err(console_only(&format!("the output of `{command}`")));
            }
            Some("-h" | "--help" | "-V" | "--version") => return Err(console_only("help")),
            _ => {}
        }
        if args.contains(&"--dry-run") {
            return Err(console_only("a dry run"));
        }
        Self::parse(args).map(|options| Self {
            windowless: true,
            ..options
        })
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
                windowless: false,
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

    #[test]
    fn windowless_runs_take_the_run_flags() {
        assert_eq!(
            RunOptions::parse_windowless(&["--exit-after", "20", "--config", "C:\\r.toml"]),
            Ok(RunOptions {
                dry_run: false,
                exit_after: Some(20),
                config: Some(PathBuf::from("C:\\r.toml")),
                windowless: true,
            })
        );
        assert_eq!(
            RunOptions::parse_windowless(&[]).map(|o| o.windowless),
            Ok(true)
        );
    }

    #[test]
    fn windowless_runs_refuse_what_prints() {
        for args in [
            &["--dry-run"][..],
            &["--exit-after", "5", "--dry-run"],
            &["list"],
            &["config", "check"],
            &["recover"],
            &["--help"],
            &["--version"],
        ] {
            let refused = RunOptions::parse_windowless(args);
            assert!(
                refused.as_ref().is_err_and(|e| e.contains("ktwm-cli.exe")),
                "{args:?}: {refused:?}"
            );
        }
        assert!(RunOptions::parse_windowless(&["--apply"]).is_err());
    }
}
