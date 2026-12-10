//! Errors the user must act on, queued for `ktwmw.exe` to show in a message box
//! (`docs/design/tray.md` › Errors to act on). A box runs a modal loop that dispatches ktwm's
//! own messages, so it never opens where an alert is raised: the alert is queued, and the box
//! opens later from the window procedure. Messages raised while a box is open join the next one.
//! Asking for a box when there is nothing to show is harmless, so every alert asks.

/// The alerts waiting for a message box.
#[derive(Debug, Default)]
pub struct Alerts {
    pending: Vec<String>,
    showing: bool,
}

impl Alerts {
    /// Queues `message` for the next box.
    pub fn push(&mut self, message: &str) {
        self.pending.push(message.to_owned());
    }

    /// The text for the next box, every queued alert in order, one per paragraph. `None` when
    /// nothing is queued, or while a box is already open (its alerts wait for it to close).
    pub fn begin(&mut self) -> Option<String> {
        if self.showing || self.pending.is_empty() {
            return None;
        }
        self.showing = true;
        Some(std::mem::take(&mut self.pending).join("\n\n"))
    }

    /// The box closed. Returns whether alerts arrived meanwhile, so another box must be asked for.
    pub fn end(&mut self) -> bool {
        self.showing = false;
        !self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::Alerts;

    #[test]
    fn a_burst_shows_one_box_with_every_message() {
        let mut alerts = Alerts::default();
        alerts.push("could not register Alt+Shift+T");
        alerts.push("could not register Alt+Shift+J");
        assert_eq!(
            alerts.begin().as_deref(),
            Some("could not register Alt+Shift+T\n\ncould not register Alt+Shift+J")
        );
        assert!(!alerts.end());
        assert_eq!(alerts.begin(), None);
    }

    #[test]
    fn alerts_raised_while_a_box_is_open_wait_for_the_next() {
        let mut alerts = Alerts::default();
        alerts.push("first");
        assert_eq!(alerts.begin().as_deref(), Some("first"));
        // The box's modal loop dispatched a config reload that failed.
        alerts.push("second");
        assert_eq!(alerts.begin(), None);
        assert!(alerts.end());
        assert_eq!(alerts.begin().as_deref(), Some("second"));
        assert!(!alerts.end());
    }

    #[test]
    fn nothing_queued_shows_nothing() {
        let mut alerts = Alerts::default();
        assert_eq!(alerts.begin(), None);
        assert!(!alerts.end());
    }
}
