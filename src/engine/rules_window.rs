//! What the rules window shows and where (`docs/design/rules-window.md`): a square per workspace
//! (1 to 9, the remote workspace) and one for apps that never tile, each listing the apps its
//! rules send there, and a list of running apps to add one. The Win32 layer paints the elements
//! [`layout`] returns and asks [`hit`] what a click landed on, so everything but the painting is
//! tested here.

use std::cmp::Ordering;

use super::bar::scale;
use super::geometry::{Rect, Size};
use super::rules::edit::Target;
use super::rules::{Action, ClassPattern, Rule, RuleId, Rules};
use super::workspace::Workspace;

/// A square's side at 100% scaling: small enough that the whole window fits a 1080p screen at
/// 150% (about 690 px of work area height).
const SQUARE: i32 = 132;

/// The window's size at 100% scaling: three squares across; three rows of them, a gap and the
/// "Other" label, and one more row.
pub const SIZE: Size = Size::new(
    2 * 20 + 3 * SQUARE + 2 * 12,
    48 + 4 * SQUARE + 2 * 12 + 40 + 40,
);

// The whole window fits a 1080p screen at 150%: 1080 px minus a 48 px taskbar is 688 px of work
// area at 96 DPI, and 1920 px is 1280.
const _: () = assert!(SIZE.h <= 688 && SIZE.w <= 1280);

/// Every Store app's window belongs to this executable, so a rule for it would catch them all
/// (`docs/compatibility.md` › Known app behaviors): the app list leaves it out.
pub const STORE_HOST: &str = "ApplicationFrameHost.exe";

/// The squares in order: workspaces 1 to 9 (three rows of three), then the remote workspace and
/// never tile.
#[must_use]
pub fn targets() -> Vec<Target> {
    Workspace::all()
        .map(Target::Workspace)
        .chain([Target::Float])
        .collect()
}

impl Target {
    /// A square's title: `1`…`9`, `Remote`, `Never tile`.
    #[must_use]
    pub fn title(self) -> String {
        match self {
            Self::Workspace(w) if w.is_remote() => "Remote".into(),
            Self::Workspace(w) => w.to_string(),
            Self::Float => "Never tile".into(),
        }
    }

    /// Where an app goes, after an arrow in the app list: `→ 8`, `→ Remote`, `→ never tile`.
    #[must_use]
    pub fn arrow(self) -> String {
        match self {
            Self::Float => "→ never tile".into(),
            other => format!("→ {}", other.title()),
        }
    }
}

/// An app in a square: one rule.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Chip {
    pub rule: RuleId,
    /// `ms-teams.exe`, `OUTLOOK.EXE · rctrl_renwnd32`, `olk.exe (all)`.
    pub text: String,
    /// The executable, for its icon.
    pub exe: String,
}

/// The rules that send apps to `target`, in file order.
#[must_use]
pub fn chips(rules: &Rules, target: Target) -> Vec<Chip> {
    rules
        .iter()
        .filter(|(_, rule)| Target::of(rule.action) == target)
        .map(|(id, rule)| Chip {
            rule: id,
            text: chip_text(rule),
            exe: rule.exe.clone(),
        })
        .collect()
}

/// The app's name without `.exe`, so it fits a square; its class if the rule has one; and
/// `(first)` for a rule that sends only the app's first window (the window writes `all`).
fn chip_text(rule: &Rule) -> String {
    let exe = rule.exe.as_str();
    let name = exe
        .len()
        .checked_sub(4)
        .filter(|&at| exe.is_char_boundary(at) && exe[at..].eq_ignore_ascii_case(".exe"))
        .map_or(exe, |at| &exe[..at]);
    let mut text = name.to_owned();
    match &rule.class {
        None => {}
        Some(ClassPattern::Exact(class)) => text = format!("{text} · {class}"),
        Some(ClassPattern::Prefix(prefix)) => text = format!("{text} · {prefix}*"),
    }
    if matches!(rule.action, Action::Workspace { all: false, .. }) {
        text.push_str(" (first)");
    }
    text
}

/// A running app the user can add.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct App {
    pub exe: String,
    /// Where its rule without a `class` sends it now, if it has one.
    pub current: Option<Target>,
}

/// The app list from the executables of the windows on screen: one entry per executable
/// (ignoring case), sorted by name, without [`STORE_HOST`]. Also says whether Store apps were
/// left out.
#[must_use]
pub fn apps<'a>(exes: impl IntoIterator<Item = &'a str>, rules: &Rules) -> (Vec<App>, bool) {
    let mut store = false;
    let mut list: Vec<App> = Vec::new();
    for exe in exes.into_iter().map(str::trim).filter(|e| !e.is_empty()) {
        if exe.eq_ignore_ascii_case(STORE_HOST) {
            store = true;
            continue;
        }
        if list.iter().any(|a| a.exe.eq_ignore_ascii_case(exe)) {
            continue;
        }
        let current = rules
            .iter()
            .find(|(_, r)| r.class.is_none() && r.exe.eq_ignore_ascii_case(exe))
            .map(|(_, r)| Target::of(r.action));
        list.push(App {
            exe: exe.to_owned(),
            current,
        });
    }
    list.sort_by(|a, b| by_name(&a.exe, &b.exe));
    (list, store)
}

fn by_name(a: &str, b: &str) -> Ordering {
    a.to_ascii_lowercase()
        .cmp(&b.to_ascii_lowercase())
        .then_with(|| a.cmp(b))
}

/// What the window holds: the rules, or the error that keeps it from editing the file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Content {
    Rules(Rules),
    Error(String),
}

/// The app list, open over the squares after a click on a square's `+`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Picker {
    pub target: Target,
    pub apps: Vec<App>,
    /// Whether Store apps were left out, which the list says.
    pub store_left_out: bool,
    /// The first row shown.
    pub scroll: usize,
}

impl Picker {
    /// The list's title.
    #[must_use]
    pub fn title(&self) -> String {
        match self.target {
            Target::Workspace(w) if w.is_remote() => "Add an app to the remote workspace".into(),
            Target::Workspace(w) => format!("Add an app to workspace {w}"),
            Target::Float => "Add an app that never tiles".into(),
        }
    }

    /// Rows in all: the apps, then "Browse for an app…".
    #[must_use]
    pub fn rows(&self) -> usize {
        self.apps.len() + 1
    }
}

/// Everything the window shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct View {
    pub content: Content,
    /// The config file's path.
    pub path: String,
    /// What the last change did, or why it failed.
    pub status: Option<String>,
    pub picker: Option<Picker>,
}

/// One thing drawn in the window.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Part {
    Title(String),
    Close,
    Square(Target),
    SquareTitle(String),
    Add(Target),
    Chip(Chip),
    Remove(RuleId),
    /// `+2 more`: rules that do not fit in their square.
    More(String),
    /// `Other`, over the remote workspace and never tile.
    SectionLabel(String),
    Path(String),
    Status(String),
    Error(String),
    /// The app list's background, over the squares.
    PickerPanel,
    PickerTitle(String),
    Back,
    App {
        index: usize,
        exe: String,
        current: Option<String>,
    },
    Browse,
    Note(String),
}

impl Part {
    /// Whether a click on it does something.
    #[must_use]
    pub const fn clickable(&self) -> bool {
        matches!(
            self,
            Self::Close
                | Self::Add(_)
                | Self::Remove(_)
                | Self::Back
                | Self::App { .. }
                | Self::Browse
        )
    }
}

/// A part and where it goes, in client pixels.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Element {
    pub rect: Rect,
    pub part: Part,
}

/// Lengths at 96 DPI, scaled by [`Metrics::new`].
struct Metrics {
    square: i32,
    /// Space between the workspaces and the "Other" label, and the label's height.
    section: i32,
    label: i32,
    margin: i32,
    title: i32,
    footer: i32,
    gap: i32,
    pad: i32,
    button: i32,
    header: i32,
    chip: i32,
    chip_gap: i32,
    remove: i32,
    row: i32,
    back: i32,
    note: i32,
}

impl Metrics {
    fn new(dpi: u32) -> Self {
        let s = |px| scale(px, dpi);
        Self {
            square: s(SQUARE),
            section: s(14),
            label: s(26),
            margin: s(20),
            title: s(48),
            footer: s(40),
            gap: s(12),
            pad: s(8),
            button: s(24),
            header: s(36),
            chip: s(26),
            chip_gap: s(4),
            remove: s(20),
            row: s(32),
            back: s(72),
            note: s(34),
        }
    }
}

/// The elements of the window at `size` (client pixels) and `dpi`, back to front.
#[must_use]
pub fn layout(view: &View, size: Size, dpi: u32) -> Vec<Element> {
    let m = Metrics::new(dpi);
    let mut out = Vec::new();
    let mut push = |rect, part| out.push(Element { rect, part });
    let inner_w = size.w - 2 * m.margin;
    push(
        Rect::new(m.margin, 0, inner_w - m.button - m.gap, m.title),
        Part::Title("App rules".into()),
    );
    push(
        Rect::new(
            size.w - m.margin - m.button,
            (m.title - m.button) / 2,
            m.button,
            m.button,
        ),
        Part::Close,
    );
    let body = Rect::new(m.margin, m.title, inner_w, size.h - m.title - m.footer);
    let footer_y = size.h - m.footer;
    let line = m.footer / 2 - m.chip_gap;
    match &view.status {
        Some(status) => {
            push(
                Rect::new(m.margin, footer_y + m.chip_gap, inner_w, line),
                Part::Path(view.path.clone()),
            );
            push(
                Rect::new(m.margin, footer_y + m.chip_gap + line, inner_w, line),
                Part::Status(status.clone()),
            );
        }
        None => push(
            Rect::new(m.margin, footer_y, inner_w, m.footer),
            Part::Path(view.path.clone()),
        ),
    }
    match (&view.content, &view.picker) {
        (Content::Error(error), _) => push(body, Part::Error(error.clone())),
        (Content::Rules(_), Some(picker)) => picker_elements(picker, body, &m, &mut push),
        (Content::Rules(rules), None) => {
            let workspaces = 3 * m.square + 2 * m.gap;
            push(
                Rect::new(body.x, body.y + workspaces + m.section, body.w, m.label),
                Part::SectionLabel("Other".into()),
            );
            for (target, rect) in squares(body, &m) {
                square(rules, target, rect, &m, &mut push);
            }
        }
    }
    out
}

/// Each square's rect in `body`, all the same size: workspaces 1 to 9 in three rows of three,
/// then, below a gap and the "Other" label, the remote workspace and never tile.
fn squares(body: Rect, m: &Metrics) -> Vec<(Target, Rect)> {
    let step = m.square + m.gap;
    let other = body.y + 3 * m.square + 2 * m.gap + m.section + m.label;
    let at = |c: i32, y: i32| Rect::new(body.x + c * step, y, m.square, m.square);
    targets()
        .into_iter()
        .zip(0..)
        .map(|(target, i)| {
            let rect = match target {
                Target::Workspace(w) if w.is_remote() => at(0, other),
                Target::Float => at(1, other),
                _ => at(i % 3, body.y + (i / 3) * step),
            };
            (target, rect)
        })
        .collect()
}

fn square(
    rules: &Rules,
    target: Target,
    rect: Rect,
    m: &Metrics,
    push: &mut impl FnMut(Rect, Part),
) {
    push(rect, Part::Square(target));
    push(
        Rect::new(
            rect.x + m.pad + m.pad / 2,
            rect.y + m.pad,
            rect.w - 3 * m.pad - m.button,
            m.button,
        ),
        Part::SquareTitle(target.title()),
    );
    push(
        Rect::new(
            rect.right() - m.pad - m.button,
            rect.y + m.pad,
            m.button,
            m.button,
        ),
        Part::Add(target),
    );
    let top = rect.y + m.header;
    let step = m.chip + m.chip_gap;
    let fit = usize::try_from((rect.bottom() - m.pad - top + m.chip_gap) / step).unwrap_or(0);
    let all = chips(rules, target);
    let shown = if all.len() > fit {
        fit.saturating_sub(1)
    } else {
        all.len()
    };
    let mut y = top;
    for chip in all.iter().take(shown) {
        let r = Rect::new(rect.x + m.pad, y, rect.w - 2 * m.pad, m.chip);
        let rule = chip.rule;
        push(r, Part::Chip(chip.clone()));
        push(
            Rect::new(
                r.right() - m.chip_gap - m.remove,
                r.y + (r.h - m.remove) / 2,
                m.remove,
                m.remove,
            ),
            Part::Remove(rule),
        );
        y += step;
    }
    if shown < all.len() && fit > 0 {
        push(
            Rect::new(rect.x + m.pad, y, rect.w - 2 * m.pad, m.chip),
            Part::More(format!("+{} more", all.len() - shown)),
        );
    }
}

fn picker_elements(picker: &Picker, body: Rect, m: &Metrics, push: &mut impl FnMut(Rect, Part)) {
    push(body, Part::PickerPanel);
    push(
        Rect::new(
            body.x + m.pad + m.pad / 2,
            body.y + m.pad,
            body.w - m.back - 4 * m.pad,
            m.chip,
        ),
        Part::PickerTitle(picker.title()),
    );
    push(
        Rect::new(
            body.right() - m.pad - m.back,
            body.y + m.pad,
            m.back,
            m.chip,
        ),
        Part::Back,
    );
    let visible = visible_rows(picker, body, m);
    let top = body.y + m.header + m.pad;
    for (slot, index) in (picker.scroll..picker.rows()).take(visible).enumerate() {
        let y = top + i32::try_from(slot).unwrap_or(0) * m.row;
        let r = Rect::new(body.x + m.pad, y, body.w - 2 * m.pad, m.row);
        let part = match picker.apps.get(index) {
            Some(app) => Part::App {
                index,
                exe: app.exe.clone(),
                current: app.current.map(Target::arrow),
            },
            None => Part::Browse,
        };
        push(r, part);
    }
    if picker.store_left_out {
        push(
            Rect::new(
                body.x + m.pad + m.pad / 2,
                body.bottom() - m.pad - m.note,
                body.w - 3 * m.pad,
                m.note,
            ),
            Part::Note(format!(
                "Store apps are not listed: they all run as {STORE_HOST}, so a rule would catch \
                 every one."
            )),
        );
    }
}

fn visible_rows(picker: &Picker, body: Rect, m: &Metrics) -> usize {
    let note = if picker.store_left_out { m.note } else { 0 };
    let space = body.bottom() - m.pad - note - (body.y + m.header + m.pad);
    usize::try_from(space / m.row.max(1)).unwrap_or(0)
}

/// The furthest the app list can scroll at `size` and `dpi`: its last row at the bottom.
#[must_use]
pub fn max_scroll(picker: &Picker, size: Size, dpi: u32) -> usize {
    let m = Metrics::new(dpi);
    let body = Rect::new(
        m.margin,
        m.title,
        size.w - 2 * m.margin,
        size.h - m.title - m.footer,
    );
    picker.rows().saturating_sub(visible_rows(picker, body, &m))
}

/// The clickable element under (`x`, `y`), front first.
#[must_use]
pub fn hit(elements: &[Element], x: i32, y: i32) -> Option<&Element> {
    elements.iter().rev().find(|e| {
        e.part.clickable()
            && x >= e.rect.x
            && x < e.rect.right()
            && y >= e.rect.y
            && y < e.rect.bottom()
    })
}

#[cfg(test)]
mod tests {
    use super::{
        App, Content, Part, Picker, SIZE, STORE_HOST, View, apps, chips, hit, layout, max_scroll,
        targets,
    };
    use crate::engine::bar::scale;
    use crate::engine::geometry::{Rect, Size};
    use crate::engine::rules::edit::Target;
    use crate::engine::rules::{RuleId, Rules};
    use crate::engine::workspace::Workspace;

    fn n(number: u8) -> Target {
        Target::Workspace(Workspace::from_number(number).unwrap_or_default())
    }

    fn rules(text: &str) -> Rules {
        Rules::parse(&format!("version = 1\n{text}")).unwrap_or_else(|e| panic!("{e}"))
    }

    fn view(rules: Rules) -> View {
        View {
            content: Content::Rules(rules),
            path: "C:\\config.toml".into(),
            status: None,
            picker: None,
        }
    }

    fn size(dpi: u32) -> Size {
        Size::new(scale(SIZE.w, dpi), scale(SIZE.h, dpi))
    }

    const RULES: &str = "\
[[rules]]\nexe = \"ms-teams.exe\"\nworkspace = 8\n\
[[rules]]\nexe = \"OUTLOOK.EXE\"\nclass = \"rctrl_renwnd32\"\nworkspace = 9\nwindows = \"all\"\n\
[[rules]]\nexe = \"olk.exe\"\nworkspace = 9\n\
[[rules]]\nexe = \"mstsc.exe\"\nworkspace = \"RDP\"\n\
[[rules]]\nexe = \"Spotify.exe\"\nfloat = true\n";

    #[test]
    fn squares_list_their_rules_with_class_and_all() {
        let rules = rules(RULES);
        let texts = |t| {
            chips(&rules, t)
                .into_iter()
                .map(|c| c.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(n(9)), ["OUTLOOK · rctrl_renwnd32", "olk (first)"]);
        assert_eq!(texts(n(8)), ["ms-teams (first)"]);
        assert_eq!(
            texts(Target::Workspace(Workspace::REMOTE)),
            ["mstsc (first)"]
        );
        assert_eq!(texts(Target::Float), ["Spotify"]);
        assert!(texts(n(1)).is_empty());
        assert_eq!(chips(&rules, n(9)).first().map(|c| c.rule), Some(RuleId(1)));
    }

    #[test]
    fn the_app_list_has_one_entry_per_app_sorted_without_store_apps() {
        let rules = rules(RULES);
        let (list, store) = apps(
            [
                "notepad.exe",
                "MS-Teams.exe",
                "ApplicationFrameHost.exe",
                "Notepad.exe",
                "",
                "Code.exe",
                "OUTLOOK.EXE",
            ],
            &rules,
        );
        let names: Vec<(&str, Option<Target>)> =
            list.iter().map(|a| (a.exe.as_str(), a.current)).collect();
        assert_eq!(
            names,
            [
                ("Code.exe", None),
                ("MS-Teams.exe", Some(n(8))),
                ("notepad.exe", None),
                ("OUTLOOK.EXE", None)
            ],
            "a class rule is not where the app goes"
        );
        assert!(store);
        assert!(!apps(["a.exe"], &rules).1);
        assert_eq!(STORE_HOST, "ApplicationFrameHost.exe");
    }

    #[test]
    fn eleven_squares_fit_side_by_side_inside_the_window_at_any_scale() {
        for dpi in [96, 120, 144, 192] {
            let size = size(dpi);
            let elements = layout(&view(rules(RULES)), size, dpi);
            let squares: Vec<Rect> = elements
                .iter()
                .filter(|e| matches!(e.part, Part::Square(_)))
                .map(|e| e.rect)
                .collect();
            assert_eq!(squares.len(), targets().len());
            let window = Rect::new(0, 0, size.w, size.h);
            for (i, a) in squares.iter().enumerate() {
                assert!(window.contains(*a), "{dpi}: {a:?}");
                for b in &squares[i + 1..] {
                    assert!(!a.overlaps(*b), "{dpi}: {a:?} {b:?}");
                }
            }
            for e in &elements {
                assert!(window.contains(e.rect), "{dpi}: {e:?}");
            }
        }
    }

    #[test]
    fn squares_are_equal_and_the_other_section_stands_apart() {
        for dpi in [96, 144] {
            let elements = layout(&view(rules(RULES)), size(dpi), dpi);
            let square = |t: Target| {
                elements
                    .iter()
                    .find(|e| e.part == Part::Square(t))
                    .map(|e| e.rect)
                    .unwrap_or_else(|| panic!("no square {t:?}"))
            };
            let one = square(n(1));
            assert_eq!(one.w, one.h, "{dpi}: a true square");
            for t in targets() {
                let r = square(t);
                assert_eq!((r.w, r.h), (one.w, one.h), "{dpi}: {t:?}");
            }
            let seven = square(n(7));
            let remote = square(Target::Workspace(Workspace::REMOTE));
            let label = elements
                .iter()
                .find(|e| e.part == Part::SectionLabel("Other".into()))
                .map(|e| e.rect)
                .unwrap_or_else(|| panic!("no label"));
            let row_gap = square(n(4)).y - one.bottom();
            assert!(label.y - seven.bottom() > row_gap, "{dpi}: a wider gap");
            assert!(label.bottom() <= remote.y, "{dpi}: the label is above");
            assert_eq!(remote.x, seven.x);
            assert_eq!(square(Target::Float).x, square(n(8)).x);
        }
    }

    #[test]
    fn chips_drop_exe_but_not_other_endings() {
        let rules = rules(
            "[[rules]]\nexe = \"Code.EXE\"\nfloat = true\n\
             [[rules]]\nexe = \"tool.exe.bin\"\nfloat = true\n",
        );
        let texts: Vec<String> = chips(&rules, Target::Float)
            .into_iter()
            .map(|c| c.text)
            .collect();
        assert_eq!(texts, ["Code", "tool.exe.bin"]);
    }

    #[test]
    fn clicks_find_the_plus_the_cross_and_the_close_button() {
        let elements = layout(&view(rules(RULES)), size(144), 144);
        let center = |part: &Part| {
            elements
                .iter()
                .find(|e| e.part == *part)
                .map(|e| (e.rect.x + e.rect.w / 2, e.rect.y + e.rect.h / 2))
                .unwrap_or_else(|| panic!("no {part:?}"))
        };
        for part in [
            Part::Add(n(3)),
            Part::Add(Target::Float),
            Part::Remove(RuleId(2)),
            Part::Close,
        ] {
            let (x, y) = center(&part);
            assert_eq!(hit(&elements, x, y).map(|e| &e.part), Some(&part));
        }
        let chip = elements
            .iter()
            .find(|e| matches!(e.part, Part::Chip(_)))
            .map(|e| (e.rect.x + 2, e.rect.y + 2))
            .unwrap_or_default();
        assert_eq!(
            hit(&elements, chip.0, chip.1),
            None,
            "a chip itself does nothing"
        );
    }

    #[test]
    fn rules_that_do_not_fit_are_counted() {
        let many: String = (0..9)
            .map(|i| format!("[[rules]]\nexe = \"app{i}.exe\"\nworkspace = 2\n"))
            .collect();
        let elements = layout(&view(rules(&many)), size(96), 96);
        let shown = elements
            .iter()
            .filter(|e| matches!(e.part, Part::Remove(_)))
            .count();
        let more: Vec<&Part> = elements
            .iter()
            .map(|e| &e.part)
            .filter(|p| matches!(p, Part::More(_)))
            .collect();
        assert!(shown < 9);
        assert_eq!(more, [&Part::More(format!("+{} more", 9 - shown))]);
    }

    #[test]
    fn the_app_list_replaces_the_squares_and_scrolls_to_browse() {
        let apps: Vec<App> = (0..40)
            .map(|i| App {
                exe: format!("app{i:02}.exe"),
                current: (i == 0).then_some(n(4)),
            })
            .collect();
        let mut picker = Picker {
            target: n(8),
            apps,
            store_left_out: true,
            scroll: 0,
        };
        let mut v = view(rules(RULES));
        v.picker = Some(picker.clone());
        let elements = layout(&v, size(96), 96);
        assert!(
            !elements
                .iter()
                .any(|e| matches!(e.part, Part::Square(_) | Part::Add(_)))
        );
        assert!(
            elements
                .iter()
                .any(|e| e.part == Part::PickerTitle("Add an app to workspace 8".into()))
        );
        assert!(elements.iter().any(
            |e| matches!(&e.part, Part::App { index: 0, current: Some(c), .. } if c == "→ 4")
        ));
        assert!(
            !elements.iter().any(|e| e.part == Part::Browse),
            "below the fold"
        );
        assert!(elements.iter().any(|e| matches!(e.part, Part::Note(_))));
        picker.scroll = max_scroll(&picker, size(96), 96);
        assert!(picker.scroll > 0);
        v.picker = Some(picker);
        let elements = layout(&v, size(96), 96);
        let last = elements
            .iter()
            .rev()
            .find(|e| matches!(e.part, Part::App { .. } | Part::Browse));
        assert_eq!(last.map(|e| &e.part), Some(&Part::Browse));
    }

    #[test]
    fn a_file_with_errors_shows_the_error_and_nothing_to_click_but_close() {
        let mut v = view(Rules::NONE);
        v.content = Content::Error("line 3: unknown field".into());
        let elements = layout(&v, size(96), 96);
        let clickable: Vec<&Part> = elements
            .iter()
            .map(|e| &e.part)
            .filter(|p| p.clickable())
            .collect();
        assert_eq!(clickable, [&Part::Close]);
        assert!(
            elements
                .iter()
                .any(|e| e.part == Part::Error("line 3: unknown field".into()))
        );
    }

    #[test]
    fn titles_and_arrows_name_the_remote_workspace_and_never_tile() {
        let remote = Target::Workspace(Workspace::REMOTE);
        assert_eq!(
            targets()
                .iter()
                .map(|t| t.title())
                .collect::<Vec<_>>()
                .join(","),
            "1,2,3,4,5,6,7,8,9,Remote,Never tile"
        );
        assert_eq!(remote.arrow(), "→ Remote");
        assert_eq!(Target::Float.arrow(), "→ never tile");
        let picker = |target| {
            Picker {
                target,
                apps: Vec::new(),
                store_left_out: false,
                scroll: 0,
            }
            .title()
        };
        assert_eq!(picker(remote), "Add an app to the remote workspace");
        assert_eq!(picker(Target::Float), "Add an app that never tiles");
    }
}
