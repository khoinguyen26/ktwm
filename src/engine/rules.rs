//! The user's app rules, from the config file (`docs/configuration.md`; the reasoning is in
//! `docs/design/rules.md`). A rule matches windows by executable and class, never by title, and
//! either floats them or sends an app's first window (or every window) to a workspace.
//!
//! Only parsing and matching live here; the Win32 layer reads the file, [`classify`] applies
//! float rules, and the model applies workspace rules ([`Route`]).
//!
//! [`classify`]: super::classify::classify

use std::fmt;

use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};
use toml::Spanned;

use super::classify::WindowFacts;
use super::workspace::Workspace;

pub mod edit;

/// The config file format this ktwm reads (`version = 1`).
pub const VERSION: i64 = 1;

/// The rules of a config file, in file order: the first one that matches a window wins.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Rules {
    rules: Vec<Rule>,
}

/// One `[[rules]]` table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule {
    /// The executable's file name, compared ignoring case.
    pub exe: String,
    /// The window class; `None` matches every class.
    pub class: Option<ClassPattern>,
    pub action: Action,
}

/// How a rule matches a window class.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ClassPattern {
    /// `class = "Notepad"`: exactly this class.
    Exact(String),
    /// `class = "WindowsForms10.Window.*"`: classes that start with this.
    Prefix(String),
}

/// What a rule does to the windows it matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    /// `float = true`: never tiled.
    Float,
    /// `workspace = N`: the app's first window (or, with `all`, every window) joins workspace N
    /// of the monitor it opens on.
    Workspace { workspace: Workspace, all: bool },
}

/// A rule's place in the file, from 0. Users see [`RuleId::number`], from 1.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RuleId(pub usize);

impl RuleId {
    /// The rule's number as users count them: 1 for the first `[[rules]]` table.
    #[must_use]
    pub const fn number(self) -> usize {
        self.0 + 1
    }
}

/// `3`: the number users see.
impl fmt::Display for RuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.number())
    }
}

/// Where a workspace rule sends the windows it matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Route {
    pub rule: RuleId,
    pub workspace: Workspace,
    /// `windows = "all"`: every matching window, not only the first.
    pub all: bool,
}

/// Why a config file could not be read: the message, and the line it is about when known.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigError {
    /// The line in the file, from 1.
    pub line: Option<usize>,
    pub message: String,
}

/// `line 12: unknown field ...`, or the bare message when no line is known.
impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl Rules {
    /// No rules: what ktwm uses when there is no config file.
    pub const NONE: Self = Self { rules: Vec::new() };

    /// Parses a config file's text. Unknown keys, values out of range, and rules that make no
    /// sense are errors, so a typo is never silently ignored.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let raw: RawConfig = toml::from_str(text).map_err(|e| ConfigError {
            line: e.span().map(|span| line_of(text, span.start)),
            message: e.message().trim().to_owned(),
        })?;
        if *raw.version.get_ref() != VERSION {
            return Err(error(
                text,
                raw.version.span().start,
                format!(
                    "version {} is not supported; this ktwm reads version {VERSION}",
                    raw.version.get_ref()
                ),
            ));
        }
        let rules = raw
            .rules
            .into_iter()
            .map(|rule| {
                let start = rule.span().start;
                rule.into_inner().check(text, start)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { rules })
    }

    /// The first rule that matches `facts`, with its id. Callers check the ignore rules first:
    /// a rule never makes ktwm touch a window it would otherwise leave alone.
    #[must_use]
    pub fn find(&self, facts: &WindowFacts) -> Option<(RuleId, &Rule)> {
        self.iter().find(|(_, rule)| rule.matches(facts))
    }

    /// Where the first matching rule sends the window, if it is a workspace rule.
    #[must_use]
    pub fn route(&self, facts: &WindowFacts) -> Option<Route> {
        let (
            rule,
            &Rule {
                action: Action::Workspace { workspace, all },
                ..
            },
        ) = self.find(facts)?
        else {
            return None;
        };
        Some(Route {
            rule,
            workspace,
            all,
        })
    }

    /// Every rule with its id, in file order.
    pub fn iter(&self) -> impl Iterator<Item = (RuleId, &Rule)> {
        self.rules.iter().enumerate().map(|(i, r)| (RuleId(i), r))
    }

    /// The rules that are new since `old`, or whose action changed: no rule of `old` has the same
    /// executable, class and action. The rules window moves the open windows these match
    /// (`docs/design/rules-window.md` › Applying rules to open windows).
    #[must_use]
    pub fn changed_since(&self, old: &Self) -> Vec<RuleId> {
        self.iter()
            .filter(|(_, rule)| {
                !old.rules.iter().any(|o| {
                    o.exe.eq_ignore_ascii_case(&rule.exe)
                        && o.class == rule.class
                        && o.action == rule.action
                })
            })
            .map(|(id, _)| id)
            .collect()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

impl Rule {
    /// Whether this rule matches a window with these facts.
    #[must_use]
    pub fn matches(&self, facts: &WindowFacts) -> bool {
        facts.exe.eq_ignore_ascii_case(&self.exe)
            && match &self.class {
                None => true,
                Some(ClassPattern::Exact(class)) => facts.class == *class,
                Some(ClassPattern::Prefix(prefix)) => facts.class.starts_with(prefix.as_str()),
            }
    }
}

/// `ms-teams.exe class TeamsWebView: workspace 8, first window`, as `ktwm-cli config check` prints
/// a rule.
impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.exe)?;
        match &self.class {
            None => {}
            Some(ClassPattern::Exact(class)) => write!(f, " class {class}")?,
            Some(ClassPattern::Prefix(prefix)) => write!(f, " class {prefix}*")?,
        }
        match self.action {
            Action::Float => f.write_str(": float"),
            Action::Workspace { workspace, all } => {
                let which = if all { "every window" } else { "first window" };
                write!(f, ": workspace {workspace}, {which}")
            }
        }
    }
}

/// The file as written, before the checks that need more than one key.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    version: Spanned<i64>,
    #[serde(default)]
    rules: Vec<Spanned<RawRule>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    exe: Spanned<String>,
    class: Option<Spanned<String>>,
    workspace: Option<WorkspaceValue>,
    float: Option<Spanned<bool>>,
    windows: Option<Spanned<Windows>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Windows {
    First,
    All,
}

impl RawRule {
    /// Checks the rule that starts at byte `start` of `text` and turns it into a [`Rule`].
    fn check(self, text: &str, start: usize) -> Result<Rule, ConfigError> {
        let exe = self.exe.get_ref().trim();
        if exe.is_empty() || exe.contains(['\\', '/']) {
            return Err(error(
                text,
                self.exe.span().start,
                format!("exe must be a file name such as \"ms-teams.exe\", not {exe:?}"),
            ));
        }
        let class = match self.class {
            None => None,
            Some(class) => {
                let pattern = class.get_ref();
                if pattern.is_empty() {
                    return Err(error(
                        text,
                        class.span().start,
                        "class is empty; leave it out to match every window of the app",
                    ));
                }
                Some(match pattern.strip_suffix('*') {
                    Some(prefix) => ClassPattern::Prefix(prefix.to_owned()),
                    None => ClassPattern::Exact(pattern.clone()),
                })
            }
        };
        if let Some(float) = &self.float
            && !float.get_ref()
        {
            return Err(error(
                text,
                float.span().start,
                "float can only be true; to tile the app, remove the rule",
            ));
        }
        let action = match (self.workspace, self.float, self.windows) {
            (Some(_), Some(_), _) => {
                return Err(error(
                    text,
                    start,
                    "a rule has either workspace or float, not both",
                ));
            }
            (None, None, _) => {
                return Err(error(text, start, "a rule needs workspace or float"));
            }
            (None, Some(_), Some(windows)) => {
                return Err(error(
                    text,
                    windows.span().start,
                    "windows only goes with workspace",
                ));
            }
            (None, Some(_), None) => Action::Float,
            (Some(WorkspaceValue(workspace)), None, windows) => Action::Workspace {
                workspace,
                all: matches!(windows.map(Spanned::into_inner), Some(Windows::All)),
            },
        };
        Ok(Rule {
            exe: exe.to_owned(),
            class,
            action,
        })
    }
}

/// `workspace = 3` or `workspace = "RDP"`.
struct WorkspaceValue(Workspace);

impl<'de> Deserialize<'de> for WorkspaceValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(WorkspaceVisitor)
    }
}

struct WorkspaceVisitor;

impl Visitor<'_> for WorkspaceVisitor {
    type Value = WorkspaceValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a workspace: 1 to 9, or \"RDP\"")
    }

    fn visit_i64<E: de::Error>(self, n: i64) -> Result<Self::Value, E> {
        u8::try_from(n)
            .ok()
            .filter(|n| (1..=9).contains(n))
            .and_then(Workspace::from_number)
            .map(WorkspaceValue)
            .ok_or_else(|| {
                E::custom(format!(
                    "workspace {n} does not exist; use 1 to 9 or \"RDP\""
                ))
            })
    }

    fn visit_u64<E: de::Error>(self, n: u64) -> Result<Self::Value, E> {
        self.visit_i64(i64::try_from(n).unwrap_or(i64::MAX))
    }

    fn visit_str<E: de::Error>(self, s: &str) -> Result<Self::Value, E> {
        if s.eq_ignore_ascii_case("RDP") {
            Ok(WorkspaceValue(Workspace::REMOTE))
        } else {
            Err(E::custom(format!(
                "workspace {s:?} does not exist; use 1 to 9 or \"RDP\""
            )))
        }
    }
}

/// An error about the text at byte `at`.
fn error(text: &str, at: usize, message: impl Into<String>) -> ConfigError {
    ConfigError {
        line: Some(line_of(text, at)),
        message: message.into(),
    }
}

/// The line, from 1, that holds byte `at` of `text`.
fn line_of(text: &str, at: usize) -> usize {
    text.get(..at).unwrap_or(text).matches('\n').count() + 1
}

#[cfg(test)]
mod tests {
    use super::{Action, ClassPattern, ConfigError, Rule, RuleId, Rules};
    use crate::engine::{WindowFacts, Workspace};

    fn n(number: u8) -> Workspace {
        Workspace::from_number(number).unwrap_or_default()
    }

    fn window(exe: &str, class: &str) -> WindowFacts {
        WindowFacts {
            exe: exe.into(),
            class: class.into(),
            ..WindowFacts::default()
        }
    }

    fn parse(text: &str) -> Rules {
        match Rules::parse(text) {
            Ok(rules) => rules,
            Err(e) => panic!("{e}"),
        }
    }

    /// The error for `text`, which must not parse.
    fn fails(text: &str) -> ConfigError {
        match Rules::parse(text) {
            Ok(rules) => panic!("parsed: {rules:?}"),
            Err(e) => e,
        }
    }

    const EXAMPLE: &str = r#"version = 1

[[rules]]
exe = "ms-teams.exe"
workspace = 8

[[rules]]
exe = "OUTLOOK.EXE"
class = "rctrl_renwnd32"   # its main window only
workspace = 9
windows = "all"

[[rules]]
exe = "vmconnect.exe"
class = "WindowsForms10.Window.*"
workspace = "RDP"

[[rules]]
exe = "Spotify.exe"
float = true
"#;

    #[test]
    fn the_documented_example_parses() {
        let rules = parse(EXAMPLE);
        let all: Vec<&Rule> = rules.iter().map(|(_, r)| r).collect();
        assert_eq!(
            all,
            vec![
                &Rule {
                    exe: "ms-teams.exe".into(),
                    class: None,
                    action: Action::Workspace {
                        workspace: n(8),
                        all: false
                    },
                },
                &Rule {
                    exe: "OUTLOOK.EXE".into(),
                    class: Some(ClassPattern::Exact("rctrl_renwnd32".into())),
                    action: Action::Workspace {
                        workspace: n(9),
                        all: true
                    },
                },
                &Rule {
                    exe: "vmconnect.exe".into(),
                    class: Some(ClassPattern::Prefix("WindowsForms10.Window.".into())),
                    action: Action::Workspace {
                        workspace: Workspace::REMOTE,
                        all: false
                    },
                },
                &Rule {
                    exe: "Spotify.exe".into(),
                    class: None,
                    action: Action::Float,
                },
            ]
        );
    }

    #[test]
    fn a_file_with_only_a_version_has_no_rules() {
        let rules = parse("version = 1\n");
        assert!(rules.is_empty());
        assert_eq!(rules, Rules::NONE);
    }

    #[test]
    fn rules_print_as_config_check_shows_them() {
        let printed: Vec<String> = parse(EXAMPLE).iter().map(|(_, r)| r.to_string()).collect();
        assert_eq!(
            printed,
            vec![
                "ms-teams.exe: workspace 8, first window",
                "OUTLOOK.EXE class rctrl_renwnd32: workspace 9, every window",
                "vmconnect.exe class WindowsForms10.Window.*: workspace RDP, first window",
                "Spotify.exe: float",
            ]
        );
    }

    #[test]
    fn errors_name_the_line() {
        let cases: &[(&str, usize, &str)] = &[
            ("", 1, "missing field `version`"),
            ("version = 2\n", 1, "version 2 is not supported"),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkpace = 3\n",
                4,
                "unknown field `workpace`",
            ),
            (
                "version = 1\nverbose = true\n",
                2,
                "unknown field `verbose`",
            ),
            (
                "version = 1\n[[rules]]\nworkspace = 3\n",
                2,
                "missing field `exe`",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkspace = 10\n",
                4,
                "workspace 10 does not exist",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkspace = 0\n",
                4,
                "workspace 0 does not exist",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkspace = \"web\"\n",
                4,
                "workspace \"web\" does not exist",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\n",
                2,
                "needs workspace or float",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkspace = 3\nfloat = true\n",
                2,
                "not both",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nfloat = false\n",
                4,
                "float can only be true",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nfloat = true\nwindows = \"all\"\n",
                5,
                "windows only goes with workspace",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkspace = 3\nwindows = \"some\"\n",
                5,
                "unknown variant `some`",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"C:\\\\Apps\\\\a.exe\"\nfloat = true\n",
                3,
                "must be a file name",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"\"\nfloat = true\n",
                3,
                "must be a file name",
            ),
            (
                "version = 1\n[[rules]]\nexe = \"a.exe\"\nclass = \"\"\nfloat = true\n",
                4,
                "class is empty",
            ),
            ("version = 1\n[[rules]\n", 2, ""),
        ];
        for &(text, line, message) in cases {
            let e = fails(text);
            assert_eq!(e.line, Some(line), "{text:?}: {e}");
            assert!(e.message.contains(message), "{text:?}: {e}");
            assert!(e.to_string().starts_with(&format!("line {line}: ")));
        }
    }

    #[test]
    fn exe_ignores_case_and_class_matches_exactly_or_by_prefix() {
        let rules = parse(EXAMPLE);
        let id =
            |exe: &str, class: &str| rules.find(&window(exe, class)).map(|(id, _)| id.number());
        assert_eq!(id("MS-Teams.EXE", "TeamsWebView"), Some(1));
        assert_eq!(id("outlook.exe", "rctrl_renwnd32"), Some(2));
        assert_eq!(id("outlook.exe", "rctrl_renwnd32_x"), None, "exact class");
        assert_eq!(
            id("outlook.exe", "RCTRL_RENWND32"),
            None,
            "class is case-sensitive"
        );
        assert_eq!(
            id("vmconnect.exe", "WindowsForms10.Window.8.app.0.aa"),
            Some(3)
        );
        assert_eq!(id("vmconnect.exe", "WindowsForms10.STATIC"), None);
        assert_eq!(id("teams.exe", "TeamsWebView"), None);
        assert_eq!(id("", ""), None, "an unknown executable matches nothing");
    }

    #[test]
    fn the_first_matching_rule_wins() {
        let rules = parse(
            "version = 1\n\
             [[rules]]\nexe = \"a.exe\"\nclass = \"Dialog\"\nfloat = true\n\
             [[rules]]\nexe = \"a.exe\"\nworkspace = 2\n",
        );
        let dialog = window("a.exe", "Dialog");
        let main = window("a.exe", "Main");
        assert_eq!(rules.find(&dialog).map(|(id, _)| id.number()), Some(1));
        assert_eq!(rules.route(&dialog), None, "a float rule routes nothing");
        let route = rules.route(&main);
        assert_eq!(
            route.map(|r| (r.rule.number(), r.workspace, r.all)),
            Some((2, n(2), false))
        );
    }

    #[test]
    fn rule_ids_count_from_one_for_users() {
        let rules = parse(EXAMPLE);
        let ids: Vec<String> = rules.iter().map(|(id, _)| id.to_string()).collect();
        assert_eq!(ids, vec!["1", "2", "3", "4"]);
        assert_eq!(RuleId(0).number(), 1);
    }

    #[test]
    fn changed_rules_are_new_or_retargeted_ones() {
        let old = parse(
            "version = 1
             [[rules]]
exe = \"a.exe\"
workspace = 2
             [[rules]]
exe = \"b.exe\"
float = true
             [[rules]]
exe = \"c.exe\"
class = \"Main\"
workspace = 3
",
        );
        let new = parse(
            "version = 1
             [[rules]]
exe = \"c.exe\"
class = \"Main\"
workspace = 3
             [[rules]]
exe = \"A.EXE\"
workspace = 2
             [[rules]]
exe = \"b.exe\"
workspace = 4
             [[rules]]
exe = \"c.exe\"
workspace = 5
             [[rules]]
exe = \"d.exe\"
workspace = 6
windows = \"all\"
",
        );
        let changed: Vec<usize> = new
            .changed_since(&old)
            .iter()
            .map(|id| id.number())
            .collect();
        assert_eq!(
            changed,
            vec![3, 4, 5],
            "moving a rule or changing case is no change"
        );
        assert!(old.changed_since(&old).is_empty());
    }
}
