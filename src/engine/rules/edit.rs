//! Editing the config file's app rules in place, for the rules window
//! (`docs/design/rules-window.md` › Adding an app, Removing an app). Every edit takes the file's
//! text as it is now and returns the new text: comments, blank lines and key order survive, and
//! only `[[rules]]` tables change. The result is always checked with [`Rules::parse`], so an edit
//! never writes a file that ktwm would refuse.

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value, value};

use super::{Action, Rule, RuleId, Rules};
use crate::engine::workspace::Workspace;

/// The start of a config file that the rules window creates.
pub const NEW_FILE: &str = "\
# ktwm app rules (docs/configuration.md). The rules window edits this file; comments you add
# here are kept.
version = 1
";

/// Where an app goes: a workspace (1 to 9, or the remote workspace), or never tiled.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Target {
    Workspace(Workspace),
    Float,
}

impl Target {
    /// The target of a rule's action.
    #[must_use]
    pub const fn of(action: Action) -> Self {
        match action {
            Action::Workspace { workspace, .. } => Self::Workspace(workspace),
            Action::Float => Self::Float,
        }
    }
}

/// Sends `exe` to `target`. An app's rule without a `class` is changed in place (so an app has
/// at most one such rule, and adding it elsewhere moves it); otherwise a new rule is added at the
/// end, after any of the app's rules with a `class`, which keep winning for their windows. A
/// workspace rule gets `windows = "all"`: every window of the app goes there, now and later
/// (decided 2026-12-11). `text` is the file as it is now; empty when there is no file. Returns
/// the new text.
pub fn add(text: &str, exe: &str, target: Target) -> Result<String, String> {
    let exe = exe.trim();
    if exe.is_empty() || exe.contains(['\\', '/']) {
        return Err(format!("{exe:?} is not an executable's file name"));
    }
    let text = if text.trim().is_empty() {
        NEW_FILE
    } else {
        text
    };
    let rules = Rules::parse(text).map_err(|e| e.to_string())?;
    let mut doc = document(text)?;
    let existing = broad_rule(&rules, exe);
    let tables = rule_tables(&mut doc)?;
    match existing.and_then(|id| tables.get_mut(id.0)) {
        Some(table) => retarget(table, target),
        None => {
            let mut table = Table::new();
            table.insert("exe", value(exe));
            retarget(&mut table, target);
            // One blank line before each new rule, as the examples in the docs have.
            table.decor_mut().set_prefix("\n");
            tables.push(table);
        }
    }
    checked(&doc)
}

/// Removes rule `rule` (its `[[rules]]` table) with the comment lines directly above it. A
/// comment set apart from the rule by a blank line stays. `expected` is the rule as the window
/// showed it: if the file now has another rule there (it was edited by hand meanwhile), nothing
/// is removed.
pub fn remove(text: &str, rule: RuleId, expected: &Rule) -> Result<String, String> {
    let rules = Rules::parse(text).map_err(|e| e.to_string())?;
    if rules.iter().nth(rule.0).map(|(_, r)| r) != Some(expected) {
        return Err(
            "the file changed since the window read it; check the rules shown now and try again"
                .into(),
        );
    }
    let mut doc = document(text)?;
    let tables = rule_tables(&mut doc)?;
    let removed = tables.remove(rule.0);
    let prefix = removed
        .decor()
        .prefix()
        .and_then(|p| p.as_str())
        .unwrap_or("");
    let kept = above_comments(prefix);
    // What stays of the removed rule's prefix goes before whatever followed the rule.
    if let Some(next) = tables.get_mut(rule.0) {
        let next_prefix = next
            .decor()
            .prefix()
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_owned();
        let joined = join(kept, &next_prefix);
        next.decor_mut().set_prefix(joined);
    } else {
        let trailing = doc.trailing().as_str().unwrap_or("").to_owned();
        let joined = join(kept, &trailing);
        doc.set_trailing(joined);
    }
    checked(&doc)
}

/// The app's rule without a `class`, if any (the first one: a second would never match).
fn broad_rule(rules: &Rules, exe: &str) -> Option<RuleId> {
    rules
        .iter()
        .find(|(_, rule): &(RuleId, &Rule)| {
            rule.class.is_none() && rule.exe.eq_ignore_ascii_case(exe)
        })
        .map(|(id, _)| id)
}

fn document(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>().map_err(|e| e.to_string())
}

/// The `[[rules]]` tables, created when the file has none.
fn rule_tables(doc: &mut DocumentMut) -> Result<&mut ArrayOfTables, String> {
    if !doc.contains_key("rules") {
        doc.insert("rules", Item::ArrayOfTables(ArrayOfTables::new()));
    }
    doc.get_mut("rules")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| {
            "the rules are written as an inline array; edit them in the file, or write each as a \
             [[rules]] table"
                .to_owned()
        })
}

/// Points a rule table at `target`, keeping its other keys and the comments on a kept value.
fn retarget(table: &mut Table, target: Target) {
    match target {
        Target::Workspace(workspace) => {
            table.remove("float");
            set(table, "workspace", workspace_value(workspace));
            set(table, "windows", Value::from("all"));
        }
        Target::Float => {
            table.remove("workspace");
            table.remove("windows");
            set(table, "float", Value::from(true));
        }
    }
}

/// Sets `key` to `new`, keeping the comment after the old value (`workspace = 9  # Outlook`).
fn set(table: &mut Table, key: &str, new: Value) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(key, Item::Value(new));
        }
    }
}

fn workspace_value(workspace: Workspace) -> Value {
    if workspace.is_remote() {
        Value::from("RDP")
    } else {
        Value::from(i64::from(workspace.number()))
    }
}

/// The part of a removed table's prefix that stays: everything up to and including its last
/// blank line. The comment lines after that were directly above the rule and go with it.
fn above_comments(prefix: &str) -> &str {
    let mut end = 0;
    let mut at = 0;
    for line in prefix.split_inclusive('\n') {
        at += line.len();
        if line.trim().is_empty() {
            end = at;
        }
    }
    prefix.get(..end).unwrap_or("")
}

/// `first` then `second`, without two blank lines where they meet.
fn join(first: &str, second: &str) -> String {
    let first_ends_blank = first.ends_with("\n\n") || first == "\n";
    let second_starts_blank = second.starts_with('\n');
    if first_ends_blank && second_starts_blank {
        format!("{first}{}", &second[1..])
    } else {
        format!("{first}{second}")
    }
}

/// The document as text, if ktwm reads it back as valid rules.
fn checked(doc: &DocumentMut) -> Result<String, String> {
    let text = doc.to_string();
    Rules::parse(&text)
        .map(|_| text.clone())
        .map_err(|e| format!("the edit would make the file invalid ({e}); nothing was written"))
}

#[cfg(test)]
mod tests {
    use super::{NEW_FILE, Target, add, remove};
    use crate::engine::rules::{Action, Rule, RuleId, Rules};
    use crate::engine::workspace::Workspace;

    fn n(number: u8) -> Target {
        Target::Workspace(Workspace::from_number(number).unwrap_or_default())
    }

    /// Rule `index` of `text`, as the window would show it; any rule when there is none.
    fn nth(text: &str, index: usize) -> Rule {
        Rules::parse(text)
            .ok()
            .and_then(|rules| rules.iter().nth(index).map(|(_, r)| r.clone()))
            .or_else(|| {
                Rules::parse(FILE)
                    .ok()
                    .and_then(|r| r.iter().next().map(|(_, r)| r.clone()))
            })
            .unwrap_or_else(|| panic!("no rule"))
    }

    fn ok(result: Result<String, String>) -> String {
        result.unwrap_or_else(|e| panic!("{e}"))
    }

    fn actions(text: &str) -> Vec<(String, Option<String>, Action)> {
        let rules = Rules::parse(text).unwrap_or_else(|e| panic!("{e}: {text}"));
        rules
            .iter()
            .map(|(_, r)| {
                let class = r.class.as_ref().map(|c| format!("{c:?}"));
                (r.exe.clone(), class, r.action)
            })
            .collect()
    }

    fn workspace(number: u8, all: bool) -> Action {
        Action::Workspace {
            workspace: Workspace::from_number(number).unwrap_or_default(),
            all,
        }
    }

    const FILE: &str = "\
# My rules.
version = 1

# Teams opens on workspace 8.
[[rules]]
exe = \"ms-teams.exe\"
workspace = 8   # the chat app

[[rules]]
exe = \"OUTLOOK.EXE\"        # classic Outlook
class = \"rctrl_renwnd32\"   # its main window only
workspace = 9
windows = \"all\"

# Keep this note.

# Spotify never tiles.
[[rules]]
exe = \"Spotify.exe\"
float = true
# The end.
";

    #[test]
    fn a_new_app_gets_a_rule_at_the_end_and_nothing_else_changes() {
        let text = ok(add(FILE, "Code.exe", n(1)));
        assert_eq!(
            text,
            FILE.replace(
                "# The end.\n",
                "\n[[rules]]\nexe = \"Code.exe\"\nworkspace = 1\nwindows = \"all\"\n# The end.\n"
            ),
            "a comment at the end of the file stays at the end"
        );
    }

    #[test]
    fn a_rule_set_in_the_window_sends_every_window() {
        let first = "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkspace = 2\nwindows = \"first\"\n";
        assert_eq!(
            ok(add(first, "a.exe", n(5))),
            "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkspace = 5\nwindows = \"all\"\n"
        );
    }

    #[test]
    fn no_file_starts_one() {
        let text = ok(add("", "Code.exe", Target::Float));
        assert_eq!(
            text,
            format!("{NEW_FILE}\n[[rules]]\nexe = \"Code.exe\"\nfloat = true\n")
        );
    }

    #[test]
    fn an_app_with_a_rule_moves_in_place_keeping_its_comments() {
        let text = ok(add(FILE, "MS-TEAMS.EXE", n(3)));
        assert_eq!(
            text,
            FILE.replace(
                "workspace = 8   # the chat app\n",
                "workspace = 3   # the chat app\nwindows = \"all\"\n"
            )
        );
    }

    #[test]
    fn moving_to_never_tile_drops_the_workspace_keys() {
        let text = ok(add(FILE, "ms-teams.exe", Target::Float));
        assert!(
            text.contains("exe = \"ms-teams.exe\"\nfloat = true\n"),
            "{text}"
        );
        assert_eq!(actions(&text).first().map(|a| a.2), Some(Action::Float));
        let back = ok(add(
            &text,
            "ms-teams.exe",
            Target::Workspace(Workspace::REMOTE),
        ));
        assert!(
            back.contains("exe = \"ms-teams.exe\"\nworkspace = \"RDP\"\nwindows = \"all\"\n"),
            "{back}"
        );
    }

    #[test]
    fn an_app_with_only_class_rules_gets_a_broad_rule_after_them() {
        let text = ok(add(FILE, "outlook.exe", n(4)));
        let rules = actions(&text);
        assert_eq!(rules.len(), 4);
        assert_eq!(rules[1].2, workspace(9, true), "the class rule stays first");
        assert_eq!(
            rules[3],
            ("outlook.exe".to_owned(), None, workspace(4, true))
        );
    }

    #[test]
    fn removing_takes_the_comment_directly_above_and_keeps_the_rest() {
        let text = ok(remove(FILE, RuleId(0), &nth(FILE, 0)));
        assert_eq!(
            text,
            FILE.replace(
                "\n# Teams opens on workspace 8.\n[[rules]]\nexe = \"ms-teams.exe\"\nworkspace = 8   # the chat app\n",
                ""
            )
        );
        let text = ok(remove(FILE, RuleId(2), &nth(FILE, 2)));
        assert_eq!(
            text,
            FILE.replace(
                "# Spotify never tiles.\n[[rules]]\nexe = \"Spotify.exe\"\nfloat = true\n",
                ""
            ),
            "the note set apart by a blank line stays, and so does the end comment"
        );
    }

    #[test]
    fn removing_a_rule_without_comments_leaves_one_blank_line() {
        let text = ok(remove(FILE, RuleId(1), &nth(FILE, 1)));
        assert!(
            text.contains("workspace = 8   # the chat app\n\n# Keep this note.\n"),
            "{text}"
        );
        assert_eq!(actions(&text).len(), 2);
    }

    #[test]
    fn removing_every_rule_leaves_a_valid_file() {
        let mut text = FILE.to_owned();
        for _ in 0..3 {
            text = ok(remove(&text, RuleId(0), &nth(&text, 0)));
        }
        assert!(actions(&text).is_empty(), "{text}");
        assert!(text.starts_with("# My rules.\nversion = 1\n"), "{text}");
        assert!(text.contains("# Keep this note."), "{text}");
    }

    #[test]
    fn a_file_with_errors_is_never_edited() {
        let broken = "version = 1\n[[rules]]\nexe = \"a.exe\"\nworkpace = 3\n";
        assert!(add(broken, "b.exe", n(1)).is_err());
        assert!(remove(broken, RuleId(0), &nth(broken, 0)).is_err());
        assert!(remove(FILE, RuleId(3), &nth(FILE, 3)).is_err(), "no rule 4");
    }

    #[test]
    fn a_rule_that_changed_in_the_file_meanwhile_is_not_removed() {
        let edited = FILE.replace(
            "version = 1\n",
            "version = 1\n[[rules]]\nexe = \"new.exe\"\nfloat = true\n",
        );
        let error = remove(&edited, RuleId(0), &nth(FILE, 0))
            .err()
            .unwrap_or_default();
        assert!(error.starts_with("the file changed"), "{error}");
        assert!(
            remove(&edited, RuleId(1), &nth(FILE, 0)).is_ok(),
            "the same rule, now second"
        );
    }

    #[test]
    fn inline_rules_are_left_to_the_file() {
        let inline = "version = 1\nrules = [{ exe = \"a.exe\", float = true }]\n";
        assert!(add(inline, "b.exe", n(1)).is_err());
    }

    #[test]
    fn exe_must_be_a_file_name() {
        assert!(add(FILE, "C:\\apps\\a.exe", n(1)).is_err());
        assert!(add(FILE, "  ", n(1)).is_err());
    }
}
