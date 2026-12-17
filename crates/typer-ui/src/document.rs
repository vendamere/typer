//! One document's page: opening it, autosave, its lease, viewing, and conflict copies
//! (DESIGN.md §4: "Saving", "Writing and viewing", "Conflict copies").
//!
//! The bookkeeping is in `autosave`; this module adds the timers, the network and the page's
//! lifecycle. Every navigation is a full page load, so a page only ever opens one document.

use std::time::Duration;

use leptos::{ev, prelude::*, task::spawn_local};
use typer_core::{Document, format};
use wasm_bindgen::JsValue;

use crate::autosave::{self, DraftPlan, SaveState, Sync};
use crate::backend::{Backend, BackendError, Loaded};
use crate::route;
use crate::session::{COLUMNS, LINES_PER_PAGE, Session};
use crate::storage::{self, Draft};
use crate::writer::Writer;

/// How often things happen. The defaults are DESIGN.md's; the DOM tests shorten them.
#[derive(Clone, Copy, Debug)]
pub struct Timings {
    /// The pause in writing after which changes are saved.
    pub autosave: Duration,
    /// How often a writing tab renews its lease (which lapses after 60 s) and checks for
    /// changes made elsewhere. Saving while offline is retried as often.
    pub heartbeat: Duration,
    /// How often a viewing tab checks for a newer version.
    pub poll: Duration,
}

impl Default for Timings {
    fn default() -> Timings {
        Timings {
            autosave: Duration::from_secs(2),
            heartbeat: Duration::from_secs(20),
            poll: Duration::from_secs(5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Write, if the lease can be had; `take_over` takes it from whoever holds it.
    Write {
        take_over: bool,
    },
    View,
}

/// Why a document is open view-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Viewing {
    /// Opened for viewing (`/v/`).
    Chosen,
    /// Someone else holds the lease.
    Leased,
    /// This tab's lease was taken over.
    TakenOver,
    /// The document changed elsewhere, so this tab's text couldn't be saved.
    Changed,
    /// The document no longer exists.
    Deleted,
}

/// A document ready to show.
#[derive(Clone)]
struct Opened {
    doc: Document,
    version: String,
    lease: Option<String>,
    viewing: Option<Viewing>,
    /// The document holds recovered text that isn't saved yet.
    unsaved: bool,
    notice: Option<String>,
}

#[component]
pub fn DocumentPage<B: Backend>(
    backend: B,
    id: String,
    access: Access,
    #[prop(optional)] timings: Option<Timings>,
) -> impl IntoView {
    let timings = timings.unwrap_or_default();
    let opened = RwSignal::new(None::<Result<Opened, String>>);
    let backend = StoredValue::new_local(backend);
    {
        let (backend, id) = (backend.get_value(), id.clone());
        spawn_local(async move {
            let result = open(&backend, &id, access).await;
            if !opened.is_disposed() {
                opened.set(Some(result));
            }
        });
    }
    move || {
        match opened.get() {
        None => view! { <p class="message">"opening…"</p> }.into_any(),
        Some(Err(error)) => view! {
            <div class="message">
                <p>{error}</p>
                <p><a href="/">"documents"</a></p>
            </div>
        }
        .into_any(),
        Some(Ok(opened)) => {
            view! { <Open backend=backend.get_value() id=id.clone() opened=opened timings=timings /> }
                .into_any()
        }
    }
    }
}

async fn open<B: Backend>(backend: &B, id: &str, access: Access) -> Result<Opened, String> {
    let failed = |error: BackendError| match error {
        BackendError::NotFound => format!("there is no document called “{id}”"),
        error => format!("can't open “{id}”: {}", error.message()),
    };
    let mut loaded = backend.load(id).await.map_err(failed)?;
    let (lease, viewing) = match access {
        Access::View => (None, Some(Viewing::Chosen)),
        Access::Write { take_over } => {
            let held = storage::lease(id);
            match backend.claim(id, held.as_deref(), take_over).await {
                Ok(claimed) => {
                    storage::keep_lease(id, &claimed.lease);
                    if claimed.version != loaded.version {
                        // Saved in between. Nobody else can save now, so this is the latest.
                        loaded = backend.load(id).await.map_err(failed)?;
                    }
                    if take_over {
                        // So that reloading doesn't take over again.
                        let _ = window().history().map(|history| {
                            history.replace_state_with_url(
                                &JsValue::NULL,
                                "",
                                Some(&route::write_url(id)),
                            )
                        });
                    }
                    (Some(claimed.lease), None)
                }
                Err(BackendError::Leased) => (None, Some(Viewing::Leased)),
                Err(error) => return Err(failed(error)),
            }
        }
    };

    // Text this browser kept because it couldn't be saved.
    let mut text = loaded.text.clone();
    let mut unsaved = false;
    let mut notice = None;
    if let Some(draft) = storage::draft(id) {
        let plan = autosave::draft_plan(
            &draft.base,
            &draft.text,
            &loaded.version,
            &loaded.text,
            lease.is_some(),
        );
        match plan {
            DraftPlan::Discard => storage::clear_draft(id),
            DraftPlan::Resume if format::parse(&draft.text).is_ok() => {
                text = draft.text;
                unsaved = true;
                notice = Some("recovered text that hadn't been saved".to_owned());
            }
            _ => notice = Some(save_copy(backend, id, &draft.text).await),
        }
    }
    let doc = format::parse(&text).map_err(|error| format!("can't open “{id}”: {error}"))?;
    Ok(Opened {
        doc,
        version: loaded.version,
        lease,
        viewing,
        unsaved,
        notice,
    })
}

/// Saves text that couldn't be saved over the document as a new one, and says where it went.
/// The text stays in browser storage until a copy is made.
async fn save_copy<B: Backend>(backend: &B, id: &str, text: &str) -> String {
    let stamp = stamp();
    for n in 1..=20 {
        let name = autosave::conflict_name(id, &stamp, n);
        match backend.create(&name, Some(text)).await {
            Ok(_) => {
                storage::clear_draft(id);
                return format!("your unsaved text is in “{name}”");
            }
            Err(BackendError::AlreadyExists) => continue,
            Err(error) => {
                return format!(
                    "couldn't save your text as a copy ({}); it is kept in this browser",
                    error.message()
                );
            }
        }
    }
    "couldn't name a copy of your text; it is kept in this browser".to_owned()
}

/// The local time as `YYYY-MM-DD HH.MM`, for a conflict copy's name.
fn stamp() -> String {
    let now = js_sys::Date::new_0();
    format!(
        "{:04}-{:02}-{:02} {:02}.{:02}",
        now.get_full_year(),
        now.get_month() + 1,
        now.get_date(),
        now.get_hours(),
        now.get_minutes()
    )
}

/// An open document and everything that keeps it saved.
struct Page<B: 'static> {
    backend: StoredValue<B, LocalStorage>,
    id: StoredValue<String>,
    session: RwSignal<Session>,
    sync: StoredValue<Sync>,
    save: RwSignal<SaveState>,
    lease: StoredValue<Option<String>>,
    viewing: RwSignal<Option<Viewing>>,
    notice: RwSignal<Option<String>>,
    autosave: StoredValue<Option<TimeoutHandle>>,
    timings: Timings,
}

impl<B> Clone for Page<B> {
    fn clone(&self) -> Page<B> {
        *self
    }
}

impl<B> Copy for Page<B> {}

impl<B: Backend> Page<B> {
    /// The page has gone (a test unmounted it) while something was on its way.
    fn gone(self) -> bool {
        self.session.is_disposed()
    }

    fn writing(self) -> bool {
        self.viewing.with_untracked(Option::is_none)
    }

    fn revision(self) -> u64 {
        self.session.with_untracked(Session::revision)
    }

    fn dirty(self) -> bool {
        let revision = self.revision();
        self.sync.with_value(|s| s.is_dirty(revision))
    }

    fn text(self) -> String {
        self.session
            .with_untracked(|s| format::serialize(s.editor().document()))
    }

    fn refresh(self) {
        let state = if self.writing() {
            let revision = self.revision();
            self.sync.with_value(|s| s.state(revision))
        } else {
            SaveState::ViewOnly
        };
        if self.save.get_untracked() != state {
            self.save.set(state);
        }
    }

    fn cancel_autosave(self) {
        if let Some(timer) = self.autosave.get_value() {
            timer.clear();
        }
        self.autosave.set_value(None);
    }

    /// The document changed (or this page opened): save after a pause.
    fn changed(self) {
        self.refresh();
        self.cancel_autosave();
        if self.writing() {
            let timer = set_timeout_with_handle(move || self.save_now(), self.timings.autosave);
            self.autosave.set_value(timer.ok());
        }
    }

    /// Keeps unsaved text in browser storage, for when the page closes before it is saved.
    fn keep_draft(self) {
        if self.writing() && self.dirty() {
            let base = self.sync.with_value(|s| s.version().to_owned());
            storage::keep_draft(
                &self.id.get_value(),
                &Draft {
                    base,
                    text: self.text(),
                },
            );
        }
    }

    fn save_now(self) {
        self.cancel_autosave();
        let Some(lease) = self.lease.get_value() else {
            return;
        };
        let revision = self.revision();
        let mut base = None;
        self.sync.update_value(|s| base = s.begin(revision));
        let Some(base) = base else {
            return;
        };
        let (id, text) = (self.id.get_value(), self.text());
        // Serializing the document costs a pass over it, so this happens once per save, not
        // once per key.
        storage::keep_draft(
            &id,
            &Draft {
                base: base.clone(),
                text: text.clone(),
            },
        );
        self.refresh();
        let backend = self.backend.get_value();
        spawn_local(async move {
            let result = backend.save(&id, &lease, &base, &text).await;
            if !self.gone() {
                self.saved(result);
            }
        });
    }

    fn saved(self, result: Result<String, BackendError>) {
        let id = self.id.get_value();
        match result {
            Ok(version) => {
                self.sync.update_value(|s| s.succeeded(version.clone()));
                if self.dirty() {
                    storage::keep_draft(
                        &id,
                        &Draft {
                            base: version,
                            text: self.text(),
                        },
                    );
                    self.changed();
                } else {
                    storage::clear_draft(&id);
                }
            }
            Err(BackendError::Offline) => self.sync.update_value(Sync::went_offline),
            Err(BackendError::LeaseLost | BackendError::Leased) => self.lose(Viewing::TakenOver),
            Err(BackendError::Conflict) => self.lose(Viewing::Changed),
            Err(BackendError::NotFound) => self.lose(Viewing::Deleted),
            Err(error) => self.sync.update_value(|s| s.failed(error.message())),
        }
        self.refresh();
    }

    /// This tab can't write any more. Unsaved text becomes a conflict copy, and the page shows
    /// the latest version, view-only.
    fn lose(self, why: Viewing) {
        if !self.writing() {
            return;
        }
        self.cancel_autosave();
        let unsaved = self.dirty().then(|| self.text());
        let base = self.sync.with_value(|s| s.version().to_owned());
        self.sync.update_value(Sync::stop);
        let (id, backend) = (self.id.get_value(), self.backend.get_value());
        if why == Viewing::Changed
            && let Some(lease) = self.lease.get_value()
        {
            backend.release(&id, &lease);
        }
        self.lease.set_value(None);
        self.viewing.set(Some(why));
        self.refresh();
        spawn_local(async move {
            if let Some(text) = unsaved {
                storage::keep_draft(
                    &id,
                    &Draft {
                        base,
                        text: text.clone(),
                    },
                );
                let notice = save_copy(&backend, &id, &text).await;
                if self.gone() {
                    return;
                }
                self.notice.set(Some(notice));
            }
            if why != Viewing::Deleted {
                self.reload().await;
            }
        });
    }

    async fn reload(self) {
        let (id, backend) = (self.id.get_value(), self.backend.get_value());
        if let Ok(loaded) = backend.load(&id).await {
            self.show(loaded);
        }
    }

    /// Shows a newer version, unless this tab has changes of its own that aren't saved.
    fn show(self, loaded: Loaded) {
        if self.gone() || (self.writing() && self.dirty()) {
            return;
        }
        match format::parse(&loaded.text) {
            Ok(doc) => {
                self.session.update(|s| s.replace_document(doc));
                let revision = self.revision();
                self.sync
                    .update_value(|s| s.reloaded(loaded.version, revision));
            }
            Err(error) => self
                .notice
                .set(Some(format!("the latest version can't be shown: {error}"))),
        }
        self.refresh();
    }

    /// Renews the lease, picks up a version saved elsewhere if there is nothing to lose, and
    /// retries a save that couldn't get through.
    fn heartbeat(self) {
        if !self.writing() {
            return;
        }
        let Some(lease) = self.lease.get_value() else {
            return;
        };
        let (id, backend) = (self.id.get_value(), self.backend.get_value());
        spawn_local(async move {
            let result = backend.claim(&id, Some(&lease), false).await;
            if self.gone() || !self.writing() {
                return;
            }
            match result {
                Ok(claimed) => {
                    self.sync.update_value(Sync::came_online);
                    let elsewhere = self
                        .sync
                        .with_value(|s| !s.is_busy() && s.version() != claimed.version);
                    if elsewhere && !self.dirty() {
                        self.reload().await;
                    } else {
                        // With changes, a version saved elsewhere makes this save a conflict,
                        // which keeps them as a copy.
                        self.save_now();
                    }
                }
                Err(BackendError::Leased) => self.lose(Viewing::TakenOver),
                Err(BackendError::NotFound) => self.lose(Viewing::Deleted),
                Err(BackendError::Offline) => self.sync.update_value(Sync::lost_connection),
                Err(_) => {}
            }
            self.refresh();
        });
    }

    /// While viewing, picks up a newer version.
    fn poll(self) {
        if self.writing() || self.viewing.get_untracked() == Some(Viewing::Deleted) {
            return;
        }
        let (id, backend) = (self.id.get_value(), self.backend.get_value());
        let version = self.sync.with_value(|s| s.version().to_owned());
        spawn_local(async move {
            if let Ok(Some(loaded)) = backend.poll(&id, &version).await {
                self.show(loaded);
            }
        });
    }

    fn listen(self) {
        let heartbeat = set_interval_with_handle(move || self.heartbeat(), self.timings.heartbeat);
        let poll = set_interval_with_handle(move || self.poll(), self.timings.poll);
        let listeners = [
            // DESIGN.md §4: save whenever the window loses focus or is hidden.
            window_event_listener(ev::blur, move |_| self.save_now()),
            window_event_listener_untyped("visibilitychange", move |_| {
                if document().hidden() {
                    self.keep_draft();
                    self.save_now();
                } else {
                    // Back from sleep, perhaps: find out what happened meanwhile.
                    self.heartbeat();
                    self.poll();
                }
            }),
            window_event_listener(ev::online, move |_| self.heartbeat()),
            window_event_listener_untyped("pageshow", move |_| self.heartbeat()),
            window_event_listener_untyped("pagehide", move |_| {
                self.keep_draft();
                if let Some(lease) = self.lease.get_value() {
                    self.backend
                        .with_value(|b| b.release(&self.id.get_value(), &lease));
                }
            }),
            window_event_listener(ev::beforeunload, move |ev| {
                let busy = self.sync.with_value(Sync::is_busy);
                if self.writing() && (self.dirty() || busy) {
                    self.keep_draft();
                    ev.prevent_default();
                    ev.set_return_value("");
                }
            }),
        ];
        on_cleanup(move || {
            for listener in listeners {
                listener.remove();
            }
            if let Ok(heartbeat) = heartbeat {
                heartbeat.clear();
            }
            if let Ok(poll) = poll {
                poll.clear();
            }
            if let Some(Some(timer)) = self.autosave.try_get_value() {
                timer.clear();
            }
        });
    }
}

#[component]
fn Open<B: Backend>(backend: B, id: String, opened: Opened, timings: Timings) -> impl IntoView {
    let session = RwSignal::new(Session::new(opened.doc, COLUMNS, LINES_PER_PAGE));
    let mut sync = Sync::new(opened.version, (!opened.unsaved).then_some(0));
    if opened.viewing.is_some() {
        sync.stop();
    }
    let page = Page {
        backend: StoredValue::new_local(backend),
        id: StoredValue::new(id.clone()),
        session,
        sync: StoredValue::new(sync),
        save: RwSignal::new(SaveState::Saved),
        lease: StoredValue::new(opened.lease),
        viewing: RwSignal::new(opened.viewing),
        notice: RwSignal::new(opened.notice),
        autosave: StoredValue::new(None),
        timings,
    };
    page.listen();
    let revision = Memo::new(move |_| session.with(Session::revision));
    Effect::new(move |_| {
        // `get`, not `track`: a memo that has never been read has nothing to track.
        revision.get();
        page.changed();
    });

    let banner_id = id.clone();
    let banner = move || {
        let notice = page
            .notice
            .get()
            .map(|notice| view! { <span class="notice">{notice}</span> });
        let viewing = page
            .viewing
            .get()
            .map(|why| viewing_banner(why, &banner_id));
        view! { {notice} {viewing} }
    };
    view! {
        <Writer
            session=session
            read_only=Signal::derive(move || page.viewing.with(Option::is_some))
            save=page.save
            name=id
            banner=banner
        />
    }
}

fn viewing_banner(why: Viewing, id: &str) -> impl IntoView + use<> {
    let (text, link, href) = match why {
        Viewing::Chosen => ("view only", "write", route::write_url(id)),
        Viewing::Leased => (
            "being written elsewhere — view only",
            "take over",
            route::take_over_url(id),
        ),
        Viewing::TakenOver => (
            "taken over elsewhere — view only",
            "take over",
            route::take_over_url(id),
        ),
        Viewing::Changed => (
            "changed elsewhere — view only",
            "write",
            route::write_url(id),
        ),
        Viewing::Deleted => (
            "this document no longer exists",
            "documents",
            "/".to_owned(),
        ),
    };
    view! {
        <span class="viewing">
            {text} " · " <a href=href>{link}</a>
        </span>
    }
}
