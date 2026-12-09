//! Workspace numbers. Every monitor has [`WORKSPACES`] workspaces; one of them is shown, and the
//! windows on the others are parked off-screen (`docs/controls.md` › Workspaces).

use std::fmt;

/// Workspaces per monitor.
pub const WORKSPACES: usize = 9;

/// One of a monitor's workspaces. Users see it numbered from 1; inside it is an index from 0.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Workspace(u8);

impl Workspace {
    /// Workspace 1, shown when ktwm starts.
    pub const FIRST: Self = Self(0);

    /// Workspace `number` (1 to [`WORKSPACES`]), or `None` outside that range.
    #[must_use]
    pub fn from_number(number: u8) -> Option<Self> {
        (1..=WORKSPACES)
            .contains(&usize::from(number))
            .then(|| Self(number - 1))
    }

    /// The number users see, from 1.
    #[must_use]
    pub const fn number(self) -> u8 {
        self.0 + 1
    }

    /// The index from 0, for arrays of [`WORKSPACES`].
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// Workspaces 1 to [`WORKSPACES`] in order.
    pub fn all() -> impl Iterator<Item = Self> {
        (1..=WORKSPACES).filter_map(|n| u8::try_from(n).ok().and_then(Self::from_number))
    }
}

/// The number users see: `3`.
impl fmt::Display for Workspace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.number())
    }
}

#[cfg(test)]
mod tests {
    use super::{WORKSPACES, Workspace};

    #[test]
    fn numbers_run_from_one_to_nine() {
        assert_eq!(Workspace::from_number(0), None);
        assert_eq!(Workspace::from_number(1), Some(Workspace::FIRST));
        assert_eq!(Workspace::from_number(10), None);
        let nine = Workspace::from_number(9).map(|w| (w.number(), w.index(), w.to_string()));
        assert_eq!(nine, Some((9, 8, "9".into())));
    }

    #[test]
    fn all_lists_every_workspace_once_in_order() {
        let numbers: Vec<u8> = Workspace::all().map(Workspace::number).collect();
        assert_eq!(numbers.len(), WORKSPACES);
        assert!(numbers.windows(2).all(|p| p[1] == p[0] + 1));
    }
}
