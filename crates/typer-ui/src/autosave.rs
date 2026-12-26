//! Autosave's bookkeeping (DESIGN.md §4, "Saving"), kept free of timers, storage and the network
//! so it can be tested natively. `document` drives it.

/// What the status line says about saving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveState {
    /// Nothing is kept: there is no server (`?sample`, or the desktop app until M4).
    NotSaved,
    Saved,
    /// There are changes, waiting for a pause or on their way.
    Saving,
    /// There are changes, and the server can't be reached.
    Offline,
    /// There are changes, and the last save failed for some other reason. Saving carries on.
    Failed(String),
    /// This tab doesn't write the document.
    ViewOnly,
}

impl SaveState {
    pub fn label(&self) -> String {
        match self {
            SaveState::NotSaved => "not saved".into(),
            SaveState::Saved => "saved".into(),
            SaveState::Saving => "saving…".into(),
            SaveState::Offline => "offline — not saved".into(),
            SaveState::Failed(reason) => format!("not saved — {reason}"),
            SaveState::ViewOnly => "view only".into(),
        }
    }
}

/// Which changes have been saved, against which version.
#[derive(Clone, Debug)]
pub struct Sync {
    /// The stored version the last save (or load) left the document at.
    version: String,
    /// The session revision that version holds, if any does.
    saved: Option<u64>,
    /// The revision being saved.
    in_flight: Option<u64>,
    offline: bool,
    failed: Option<String>,
    stopped: bool,
}

impl Sync {
    /// Starts from a loaded `version`, which holds the session at `revision`. `None` means the
    /// session holds changes that aren't saved yet (text recovered from browser storage).
    pub fn new(version: String, revision: Option<u64>) -> Sync {
        Sync {
            version,
            saved: revision,
            in_flight: None,
            offline: false,
            failed: None,
            stopped: false,
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn is_dirty(&self, revision: u64) -> bool {
        self.saved != Some(revision)
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Starts saving `revision`, if there is anything to save and nothing else is on its way.
    /// Returns the version the save is based on (for `If-Match`).
    pub fn begin(&mut self, revision: u64) -> Option<String> {
        if self.stopped || self.in_flight.is_some() || !self.is_dirty(revision) {
            return None;
        }
        self.in_flight = Some(revision);
        Some(self.version.clone())
    }

    /// The save on its way was stored as `version`.
    pub fn succeeded(&mut self, version: String) {
        if let Some(revision) = self.in_flight.take() {
            self.saved = Some(revision);
        }
        self.version = version;
        self.offline = false;
        self.failed = None;
    }

    /// The save on its way didn't reach the server. It will be tried again.
    pub fn went_offline(&mut self) {
        self.in_flight = None;
        self.offline = true;
    }

    /// Something other than a save (a renewal) didn't reach the server. A save on its way is
    /// left to finish or fail by itself.
    pub fn lost_connection(&mut self) {
        self.offline = true;
    }

    /// The server answered again (a save or a renewal).
    pub fn came_online(&mut self) {
        self.offline = false;
    }

    /// The save on its way failed for another reason. It will be tried again.
    pub fn failed(&mut self, reason: String) {
        self.in_flight = None;
        self.failed = Some(reason);
    }

    /// Nothing more is saved: the lease is gone, or the document changed elsewhere.
    pub fn stop(&mut self) {
        self.in_flight = None;
        self.stopped = true;
    }

    /// A newer version was loaded into the session, now at `revision`, with nothing unsaved.
    pub fn reloaded(&mut self, version: String, revision: u64) {
        self.version = version;
        self.saved = Some(revision);
    }

    pub fn state(&self, revision: u64) -> SaveState {
        if self.stopped {
            SaveState::ViewOnly
        } else if !self.is_dirty(revision) && self.in_flight.is_none() {
            SaveState::Saved
        } else if self.offline {
            SaveState::Offline
        } else if let Some(reason) = &self.failed {
            SaveState::Failed(reason.clone())
        } else {
            SaveState::Saving
        }
    }
}

/// The longest document name, in bytes (as `typer_store::DocId` allows).
const MAX_NAME_LEN: usize = 200;

/// The name for the `n`th (from 1) conflict copy of `id`, made at `stamp` (`YYYY-MM-DD HH.MM`;
/// names can't hold `:`). The original name is shortened if the whole would be too long.
pub fn conflict_name(id: &str, stamp: &str, n: u32) -> String {
    let mut suffix = format!(" (conflict {stamp})");
    if n > 1 {
        suffix += &format!(" {n}");
    }
    let mut base = id;
    while base.len() + suffix.len() > MAX_NAME_LEN {
        let mut chars = base.chars();
        chars.next_back();
        base = chars.as_str();
    }
    format!("{}{suffix}", base.trim_end())
}

/// What to do with text kept in browser storage when a document is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftPlan {
    /// It is what the server has: nothing was lost.
    Discard,
    /// It carries on from the server's version and this tab may write: open it and save it.
    Resume,
    /// The server moved on from it, or someone else is writing: save it as a conflict copy.
    Copy,
}

pub fn draft_plan(
    draft_base: &str,
    draft_text: &str,
    server_version: &str,
    server_text: &str,
    can_write: bool,
) -> DraftPlan {
    if draft_text == server_text {
        DraftPlan::Discard
    } else if draft_base == server_version && can_write {
        DraftPlan::Resume
    } else {
        DraftPlan::Copy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_saved_once_from_the_loaded_version() {
        let mut sync = Sync::new("v1".into(), Some(0));
        assert_eq!(sync.state(0), SaveState::Saved);
        assert_eq!(sync.begin(0), None, "nothing to save");
        assert_eq!(sync.state(1), SaveState::Saving);
        assert_eq!(sync.begin(1), Some("v1".into()));
        assert_eq!(sync.begin(1), None, "already on its way");
        sync.succeeded("v2".into());
        assert_eq!(sync.state(1), SaveState::Saved);
        assert_eq!(sync.version(), "v2");
    }

    #[test]
    fn changes_made_during_a_save_are_saved_after_it() {
        let mut sync = Sync::new("v1".into(), Some(0));
        sync.begin(1);
        assert_eq!(sync.begin(3), None, "one save at a time");
        sync.succeeded("v2".into());
        assert!(sync.is_dirty(3));
        assert_eq!(sync.state(3), SaveState::Saving);
        assert_eq!(sync.begin(3), Some("v2".into()));
    }

    #[test]
    fn offline_changes_are_kept_for_the_next_try() {
        let mut sync = Sync::new("v1".into(), Some(0));
        sync.begin(1);
        sync.went_offline();
        assert_eq!(sync.state(1), SaveState::Offline);
        assert_eq!(
            sync.state(0),
            SaveState::Saved,
            "offline with nothing to save"
        );
        assert_eq!(sync.begin(2), Some("v1".into()));
        sync.succeeded("v2".into());
        assert_eq!(sync.state(2), SaveState::Saved);
    }

    #[test]
    fn a_failed_save_is_reported_until_one_succeeds() {
        let mut sync = Sync::new("v1".into(), Some(0));
        sync.begin(1);
        sync.failed("server error".into());
        assert_eq!(sync.state(1), SaveState::Failed("server error".into()));
        assert_eq!(sync.state(1).label(), "not saved — server error");
        sync.begin(1);
        sync.succeeded("v2".into());
        assert_eq!(sync.state(1), SaveState::Saved);
    }

    #[test]
    fn nothing_is_saved_once_stopped() {
        let mut sync = Sync::new("v1".into(), Some(0));
        sync.begin(1);
        sync.stop();
        assert_eq!(sync.begin(2), None);
        assert_eq!(sync.state(2), SaveState::ViewOnly);
    }

    #[test]
    fn recovered_text_is_unsaved() {
        let sync = Sync::new("v1".into(), None);
        assert!(sync.is_dirty(0));
        assert_eq!(sync.state(0), SaveState::Saving);
    }

    #[test]
    fn a_reload_leaves_nothing_to_save() {
        let mut sync = Sync::new("v1".into(), Some(0));
        sync.reloaded("v2".into(), 1);
        assert_eq!(sync.state(1), SaveState::Saved);
        assert_eq!(sync.version(), "v2");
    }

    #[test]
    fn conflict_copies_are_named_after_the_document() {
        assert_eq!(
            conflict_name("draft", "2026-12-16 14.03", 1),
            "draft (conflict 2026-12-16 14.03)"
        );
        assert_eq!(
            conflict_name("draft", "2026-12-16 14.03", 2),
            "draft (conflict 2026-12-16 14.03) 2"
        );
        let long = "é".repeat(100);
        let name = conflict_name(&long, "2026-12-16 14.03", 12);
        assert!(name.len() <= MAX_NAME_LEN);
        assert!(name.ends_with(" (conflict 2026-12-16 14.03) 12"));
        assert!(name.starts_with('é'));
    }

    #[test]
    fn a_draft_is_resumed_only_where_it_carries_on_and_may_be_written() {
        assert_eq!(draft_plan("v1", "a", "v2", "a", true), DraftPlan::Discard);
        assert_eq!(draft_plan("v1", "ab", "v1", "a", true), DraftPlan::Resume);
        assert_eq!(draft_plan("v1", "ab", "v1", "a", false), DraftPlan::Copy);
        assert_eq!(draft_plan("v1", "ab", "v2", "ac", true), DraftPlan::Copy);
    }
}
