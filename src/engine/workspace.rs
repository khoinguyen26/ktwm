//! Workspace numbers. Every monitor has [`WORKSPACES`] workspaces: nine numbered ones and the
//! remote workspace. One of them is shown, and the windows on the others are parked off-screen
//! (`docs/controls.md` › Workspaces).

use std::fmt;

/// Workspaces per monitor: 1 to 9, then the remote workspace.
pub const WORKSPACES: usize = 10;

/// One of a monitor's workspaces. Users see 1 to 9, and `RDP` for [`Workspace::REMOTE`]; inside it
/// is an index from 0.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Workspace(u8);

impl Workspace {
    /// Workspace 1, shown when ktwm starts.
    pub const FIRST: Self = Self(0);

    /// The remote workspace: Remote Desktop and Hyper-V windows float there, never resized by
    /// ktwm (`docs/design/remote-workspace.md`). Its key is `0`, after `9`.
    pub const REMOTE: Self = Self(9);

    /// The workspace on key `number`: 1 to 9, or 0 for [`Workspace::REMOTE`]. `None` otherwise.
    #[must_use]
    pub const fn from_number(number: u8) -> Option<Self> {
        match number {
            0 => Some(Self::REMOTE),
            1..=9 => Some(Self(number - 1)),
            _ => None,
        }
    }

    /// The key users press for it: 1 to 9, or 0 for [`Workspace::REMOTE`].
    #[must_use]
    pub const fn number(self) -> u8 {
        if self.is_remote() { 0 } else { self.0 + 1 }
    }

    /// The index from 0, for arrays of [`WORKSPACES`].
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// Whether this is [`Workspace::REMOTE`], where windows float instead of tiling.
    #[must_use]
    pub const fn is_remote(self) -> bool {
        self.0 == Self::REMOTE.0
    }

    /// Every workspace in index order: 1 to 9, then the remote workspace.
    pub fn all() -> impl Iterator<Item = Self> {
        (0..WORKSPACES).filter_map(|i| u8::try_from(i).ok().map(Self))
    }
}

/// What users see: `3`, or `RDP` for the remote workspace.
impl fmt::Display for Workspace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_remote() {
            f.write_str("RDP")
        } else {
            write!(f, "{}", self.number())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{WORKSPACES, Workspace};

    #[test]
    fn numbers_run_from_one_to_nine_and_zero_is_remote() {
        assert_eq!(Workspace::from_number(1), Some(Workspace::FIRST));
        assert_eq!(Workspace::from_number(10), None);
        let nine = Workspace::from_number(9).map(|w| (w.number(), w.index(), w.to_string()));
        assert_eq!(nine, Some((9, 8, "9".into())));
        let remote = Workspace::from_number(0);
        assert_eq!(remote, Some(Workspace::REMOTE));
        assert_eq!(Workspace::REMOTE.number(), 0);
        assert_eq!(Workspace::REMOTE.to_string(), "RDP");
        assert!(Workspace::REMOTE.is_remote() && !Workspace::FIRST.is_remote());
    }

    #[test]
    fn all_lists_every_workspace_once_with_remote_last() {
        let all: Vec<Workspace> = Workspace::all().collect();
        assert_eq!(all.len(), WORKSPACES);
        assert!(all.windows(2).all(|p| p[1].index() == p[0].index() + 1));
        assert_eq!(all.last(), Some(&Workspace::REMOTE));
        let numbers: Vec<u8> = all.iter().map(|w| w.number()).collect();
        assert_eq!(numbers, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 0]);
    }
}
