//! The writing screen and its event handling (DESIGN.md §5, "UI input handling").
//!
//! Text arrives through the hidden input's `beforeinput` and `compositionend`. Everything else
//! is handled by `keydown` on the window, because selecting text moves focus out of the input.
//!
//! The input holds the letter just typed while the accent menu may still replace it, and is
//! otherwise empty. The macOS menu replaces "the char before the caret": in an empty input that
//! is an empty range, and the accent would be added after the letter instead. With the letter
//! there, a choice arrives selecting it, either as text (a number key or click) or as a
//! composition (the arrow keys).

use std::time::Duration;

use leptos::{ev, html, prelude::*};
use typer_core::{InputEvent, Mode};
use web_sys::{CompositionEvent, KeyboardEvent};

use crate::autosave::SaveState;
use crate::keys::{self, Action, Platform, Press};
use crate::render;
use crate::selection::{self, Selected};
use crate::session::{COLUMNS, LINES_PER_PAGE, Session};
use crate::status::StatusLine;

/// How long a pause in writing brings the document info back.
const PAUSE: Duration = Duration::from_millis(1200);

/// What `keyCode` is while an input method is handling the key.
const KEY_CODE_COMPOSING: u32 = 229;

/// A composition in progress.
#[derive(Clone)]
struct Composition {
    /// It started over the letter just typed, so it comes from the accent menu.
    over_letter: bool,
    /// What already replaced that letter during the composition.
    replaced_with: Option<String>,
    /// `compositionend` has fired, but the engine may still be using the input.
    ended: bool,
}

#[derive(Clone, Copy)]
struct Controller {
    session: RwSignal<Session>,
    writing: RwSignal<bool>,
    pause: StoredValue<Option<TimeoutHandle>>,
    composition: StoredValue<Option<Composition>>,
    /// What the key last pressed (not a modifier) did. Its auto-repeats must do the same.
    held: StoredValue<Option<Action>>,
    /// A mouse button is down, so the document's selection may change.
    mouse_down: StoredValue<bool>,
    sink: NodeRef<html::Input>,
    sheet: NodeRef<html::Div>,
    platform: Platform,
    /// Viewing: nothing can change the document, and only paging does anything.
    read_only: Signal<bool>,
}

impl Controller {
    fn apply(self, event: InputEvent) {
        if self.read_only.get_untracked() {
            return;
        }
        let wrote = self
            .session
            .try_update(|s| s.apply(event))
            .unwrap_or_default();
        if wrote {
            self.restart_pause();
        }
        self.sync_sink();
    }

    /// Puts the letter just typed (or nothing) in the input, with the caret after it. Not
    /// during a composition, which changing the input would abort.
    fn sync_sink(self) {
        if self.composition.with_value(Option::is_some) {
            return;
        }
        let Some(sink) = self.sink.get_untracked() else {
            return;
        };
        let letter = self
            .session
            .with_untracked(|s| s.editor().just_typed())
            .map(String::from)
            .unwrap_or_default();
        if sink.value() != letter {
            sink.set_value(&letter);
        }
        // Only when focused: in WebKit, setting the selection takes the focus.
        if has_focus(&sink) {
            let end = letter.encode_utf16().count() as u32;
            let _ = sink.set_selection_range(end, end);
        }
    }

    /// Whether what is being inserted would take the place of the letter in the input, which
    /// is how the accent menu's choice arrives.
    fn over_letter(self) -> bool {
        let Some(sink) = self.sink.get_untracked() else {
            return false;
        };
        match (sink.selection_start(), sink.selection_end()) {
            (Ok(Some(0)), Ok(Some(end))) => end > 0,
            _ => false,
        }
    }

    fn can_replace_typed(self, text: &str) -> bool {
        self.session
            .with_untracked(|s| s.editor().can_replace_typed(text))
    }

    fn restart_pause(self) {
        if !self.writing.get_untracked() {
            self.writing.set(true);
        }
        if let Some(timer) = self.pause.get_value() {
            timer.clear();
        }
        let timer = set_timeout_with_handle(move || self.writing.set(false), PAUSE);
        self.pause.set_value(timer.ok());
    }

    /// Moves focus to the hidden input, which also drops any selection in the document. When
    /// the input already has focus this must do nothing, or it could end a composition.
    fn focus_sink(self) {
        let Some(sink) = self.sink.get_untracked() else {
            return;
        };
        if has_focus(&sink) {
            return;
        }
        // WebKit can keep the document's selection unless it is cleared before focusing.
        if let Ok(Some(selection)) = window().get_selection() {
            let _ = selection.remove_all_ranges();
        }
        let _ = sink.focus();
        // Focusing can select the input's contents, and the next key would look like an accent.
        self.sync_sink();
    }

    fn selected(self) -> Selected {
        // Selection is off during a preview: Enter then always means "confirm".
        if self.session.with_untracked(|s| s.preview().is_some()) {
            return Selected::Nothing;
        }
        self.sheet
            .get_untracked()
            .map_or(Selected::Nothing, |sheet| selection::selected(&sheet))
    }

    /// Input other than text and the accent menu's: unless the menu is open, the letter just
    /// typed can no longer be accented, and leaves the input. That also drops any selection in
    /// the input (Edit → Select All), which would make the next text look like an accent choice.
    fn other_input(self) {
        if self.session.with_untracked(Session::accent_menu_open) {
            return;
        }
        if self
            .session
            .with_untracked(|s| s.editor().just_typed().is_some())
        {
            self.session.update(Session::other_input);
        }
        self.sync_sink();
    }

    /// While viewing, the arrows page and nothing else happens: a key pressed by accident
    /// can't change anything. Browser shortcuts stay blocked as when writing.
    fn keydown_viewing(self, ev: &KeyboardEvent, key: &str) {
        let action = keys::action(
            Press {
                key,
                meta: ev.meta_key(),
                ctrl: ev.ctrl_key(),
                alt: ev.alt_key(),
                shift: ev.shift_key(),
            },
            self.platform,
        );
        match action {
            Action::Flip(direction) => {
                ev.prevent_default();
                self.session.update(|s| s.flip(direction));
            }
            Action::Blocked => ev.prevent_default(),
            _ => {}
        }
    }

    fn keydown(self, ev: KeyboardEvent) {
        // The button can't be down for a drag any more: a context menu can swallow its release.
        self.mouse_down.set_value(false);
        let key = ev.key();
        if self.read_only.get_untracked() {
            self.keydown_viewing(&ev, &key);
            return;
        }
        if ev.is_composing() || ev.key_code() == KEY_CODE_COMPOSING {
            // The key belongs to the input method, including an Enter or Esc that ends it, and
            // the accent menu's own keys (an engine may send the held letter's repeats this way
            // too). Only a dead key is surely other input.
            if ev.repeat() {
                if self
                    .session
                    .with_untracked(|s| s.editor().just_typed().is_some())
                {
                    self.session.update(|s| s.key_repeated(&key));
                }
            } else if key == "Dead" {
                self.other_input();
            }
            self.focus_sink();
            return;
        }
        let action = keys::action(
            Press {
                key: &key,
                meta: ev.meta_key(),
                ctrl: ev.ctrl_key(),
                alt: ev.alt_key(),
                shift: ev.shift_key(),
            },
            self.platform,
        );
        if action == Action::Ignore {
            return;
        }
        if ev.repeat() {
            if action == Action::Type
                && self
                    .session
                    .with_untracked(|s| s.editor().just_typed().is_some())
            {
                self.session.update(|s| s.key_repeated(&key));
            }
            // Esc and the toggles would just flicker on and off, and a held Tab would add
            // eight spaces that can't be taken back on every repeat. A modifier pressed during
            // the hold changes what the repeats would do (Option turns Backspace taking out
            // spaces into striking a word), and nobody pressed for that.
            if matches!(action, Action::Edit(_))
                || self.held.with_value(|held| held.as_ref() != Some(&action))
                || self.session.with_untracked(Session::swallows_repeat)
            {
                ev.prevent_default();
                return;
            }
        } else {
            self.held.set_value(Some(action.clone()));
            if self.session.with_untracked(Session::swallows_repeat) {
                self.session.update(Session::fresh_press);
            }
            self.other_input();
        }

        if matches!(key.as_str(), "Escape" | "Enter")
            && self
                .session
                .try_update(|s| s.close_accent_menu(&key))
                .unwrap_or_default()
        {
            ev.prevent_default();
            self.sync_sink();
            return;
        }

        match action {
            Action::Ignore => {}
            // Focusing during keydown is early enough for the key to type into the input.
            Action::Type => self.focus_sink(),
            Action::Edit(event) => {
                ev.prevent_default();
                self.apply(event);
                self.focus_sink();
            }
            Action::StrikeSelectionOr(event) => {
                ev.prevent_default();
                match self.selected() {
                    Selected::Nothing => self.apply(event),
                    Selected::NoText => self.session.update(|s| s.strike_selection(None)),
                    Selected::Text(range) => {
                        self.session.update(|s| s.strike_selection(Some(range)));
                    }
                }
                self.sync_sink();
                self.focus_sink();
            }
            Action::Flip(direction) => {
                ev.prevent_default();
                self.session.update(|s| s.flip(direction));
                self.sync_sink();
                self.focus_sink();
            }
            Action::Blocked | Action::PassThrough => {
                if action == Action::Blocked {
                    ev.prevent_default();
                }
                // All these can do is cancel a pending command or end the chance to accent.
                if self.session.with_untracked(|s| {
                    *s.editor().mode() != Mode::Typing || s.editor().just_typed().is_some()
                }) {
                    self.apply(InputEvent::OtherKey);
                }
            }
        }
    }

    fn beforeinput(self, ev: web_sys::InputEvent) {
        // Composition can't be cancelled, and is committed by `compositionend`. Everything else
        // is cancelled, so the input only ever holds what `sync_sink` puts in it.
        let kind = ev.input_type();
        ev.prevent_default();
        // Chrome sends an accent as `insertText` and WebKit as `insertReplacementText`.
        if !matches!(kind.as_str(), "insertText" | "insertReplacementText") {
            return;
        }
        let Some(text) = ev.data() else { return };
        // Every key press empties the input's selection, so text over the letter is the accent
        // menu's choice.
        if self.over_letter() {
            if self.can_replace_typed(&text) {
                self.composition.update_value(|composition| {
                    if let Some(composition) = composition {
                        composition.replaced_with = Some(text.clone());
                    }
                });
                self.apply(InputEvent::ReplaceTyped(text));
            } else {
                // A form not in the table: it mustn't be added after the letter instead.
                self.sync_sink();
            }
        } else if kind == "insertText" {
            self.apply(InputEvent::Text(text));
        } else {
            // Autocorrect and other substitutions are dropped.
            self.sync_sink();
        }
    }

    fn compositionstart(self) {
        self.composition.set_value(Some(Composition {
            over_letter: self.over_letter(),
            replaced_with: None,
            ended: false,
        }));
    }

    fn compositionend(self, ev: CompositionEvent) {
        let composition = self.composition.get_value();
        if let Some(text) = ev.data().filter(|text| !text.is_empty()) {
            let (over_letter, replaced_with) =
                composition.map_or((false, None), |c| (c.over_letter, c.replaced_with));
            if replaced_with.as_ref() == Some(&text) {
                // Already applied.
            } else if over_letter {
                // The accent menu's choice. One not in the table is dropped.
                if self.can_replace_typed(&text) {
                    self.apply(InputEvent::ReplaceTyped(text));
                }
            } else {
                self.apply(InputEvent::Text(text));
            }
        }
        // Not yet: WebKit ends a composition part-way through moving the accent menu's
        // selection or committing its choice, then carries on with the input's contents and
        // selection. Changing them here loses the choice, so wait until it has finished.
        self.composition.update_value(|composition| {
            if let Some(composition) = composition {
                composition.ended = true;
            }
        });
        set_timeout(move || self.composition_settled(), Duration::ZERO);
    }

    fn composition_settled(self) {
        // Unless another has started, or the screen has gone, since.
        let ended = self
            .composition
            .try_with_value(|c| c.as_ref().is_none_or(|c| c.ended));
        if ended == Some(true) {
            self.composition.set_value(None);
            self.sync_sink();
        }
    }

    /// A click that selects nothing gives focus back to the input.
    fn click(self) {
        if self.selected() == Selected::Nothing {
            self.focus_sink();
        }
    }

    /// The mouse, or another app, closes the accent menu without a choice, so the next Esc or
    /// Enter is an ordinary key again.
    fn menu_closed(self) {
        if self
            .session
            .with_untracked(|s| s.accent_menu_open() || s.editor().just_typed().is_some())
        {
            self.session.update(Session::accent_menu_closed);
            self.sync_sink();
        }
    }

    /// Only the mouse selects text: a selection by any other means (Edit → Select All) could
    /// strike everything on screen with one key.
    fn selectstart(self, ev: web_sys::Event) {
        let in_sink = self
            .sink
            .get_untracked()
            .zip(ev.target())
            .is_some_and(|(sink, target)| AsRef::<web_sys::EventTarget>::as_ref(&sink) == &target);
        if !in_sink && !self.mouse_down.get_value() {
            ev.prevent_default();
        }
    }

    fn listen(self) {
        let listeners = [
            window_event_listener(ev::keydown, move |ev| self.keydown(ev)),
            window_event_listener(ev::click, move |_| self.click()),
            window_event_listener(ev::mousedown, move |_| {
                self.mouse_down.set_value(true);
                self.menu_closed();
            }),
            window_event_listener(ev::mouseup, move |_| self.mouse_down.set_value(false)),
            // On macOS the context menu opens on the press, and the release never reaches the
            // page.
            window_event_listener(ev::contextmenu, move |_| self.mouse_down.set_value(false)),
            window_event_listener(ev::blur, move |_| {
                self.mouse_down.set_value(false);
                self.menu_closed();
            }),
            window_event_listener(ev::selectstart, move |ev| self.selectstart(ev)),
            window_event_listener(ev::paste, |ev| ev.prevent_default()),
            window_event_listener(ev::cut, |ev| ev.prevent_default()),
            window_event_listener(ev::drop, |ev| ev.prevent_default()),
            window_event_listener(ev::dragover, |ev| ev.prevent_default()),
            window_event_listener(ev::dragstart, move |ev| {
                ev.prevent_default();
                self.mouse_down.set_value(false);
            }),
        ];
        on_cleanup(move || {
            for listener in listeners {
                listener.remove();
            }
            if let Some(Some(timer)) = self.pause.try_get_value() {
                timer.clear();
            }
        });
    }
}

fn has_focus(sink: &web_sys::HtmlInputElement) -> bool {
    document().active_element().as_ref() == Some(sink.as_ref())
}

/// The screen for one document: writing, or viewing when `read_only`. `banner` is shown above
/// the status line (view-only and conflict notices); `save` and `name` are shown in it.
#[component]
pub fn Writer(
    session: RwSignal<Session>,
    #[prop(into, default = Signal::stored(false))] read_only: Signal<bool>,
    #[prop(into, default = Signal::stored(SaveState::NotSaved))] save: Signal<SaveState>,
    #[prop(optional)] name: Option<String>,
    #[prop(optional, into)] banner: Option<ViewFn>,
) -> impl IntoView {
    let user_agent = window().navigator().user_agent().unwrap_or_default();
    let controller = Controller {
        session,
        writing: RwSignal::new(false),
        pause: StoredValue::new(None),
        composition: StoredValue::new(None),
        held: StoredValue::new(None),
        mouse_down: StoredValue::new(false),
        sink: NodeRef::new(),
        sheet: NodeRef::new(),
        platform: Platform::from_user_agent(&user_agent),
        read_only,
    };
    let Controller {
        session,
        writing,
        sink,
        sheet,
        ..
    } = controller;
    controller.listen();

    let confirming = Memo::new(move |_| session.with(|s| s.preview().is_some()));
    Effect::new(move |_| {
        // On opening, and when a preview starts (which clears the selection).
        confirming.track();
        if sink.get().is_some() {
            controller.focus_sink();
        }
    });

    let rows = Memo::new(move |_| session.with(render::rows));
    // Each row has its own memo, so only rows that change are re-rendered; re-rendering a row
    // would destroy a selection in it.
    let row_views = (0..LINES_PER_PAGE)
        .map(|i| {
            let row = Memo::new(move |_| rows.with(|rows| rows[i].clone()));
            view! {
                <div class="row">
                    {move || {
                        row.with(|segments| {
                            segments
                                .iter()
                                .map(|segment| {
                                    view! {
                                        <span
                                            class=segment.class()
                                            data-b=segment.block.to_string()
                                            data-off=segment.offset.to_string()
                                            style=segment.width.map(|w| format!("width:{w}ch"))
                                        >
                                            {segment.text.clone()}
                                        </span>
                                    }
                                })
                                .collect_view()
                        })
                    }}
                </div>
            }
        })
        .collect_view();

    let cursor = Memo::new(move |_| {
        session.with(|s| {
            let (row, column) = s.cursor()?;
            let editor = s.editor();
            Some((
                row,
                column,
                editor.bold(),
                editor.italic(),
                *editor.mode() != Mode::Typing,
            ))
        })
    });
    let cursor_view = move || {
        // Nothing is typed while viewing, so there is no cursor.
        if read_only.get() {
            return None;
        }
        cursor.get().map(|(row, column, bold, italic, strike)| {
            view! {
                <div
                    class="cursor"
                    class:bold=bold
                    class:italic=italic
                    class:strike=strike
                    style=format!("--row:{row};--column:{column}")
                    aria-hidden="true"
                ></div>
            }
        })
    };

    let caret = Memo::new(move |_| session.with(Session::caret));
    let holds_letter = Memo::new(move |_| session.with(|s| s.editor().just_typed().is_some()));
    let sink_position = move || {
        let (row, column) = caret.get();
        // A letter in the input lies over the same letter on screen, so the input's caret is
        // still the cursor.
        let held = usize::from(holds_letter.get());
        format!(
            "--row:{row};--column:{};--held:{held}",
            column.saturating_sub(held)
        )
    };

    view! {
        <main
            class="typer"
            class:confirming=move || confirming.get()
            style=format!("--columns:{COLUMNS};--lines:{LINES_PER_PAGE}")
        >
            <div class="sheet" node_ref=sheet>
                {row_views}
                {cursor_view}
                // It follows the cursor, because the system opens the accent menu, emoji picker
                // and input-method windows at the caret of the focused input.
                <Show when=move || !read_only.get()>
                <input
                    class="sink"
                    node_ref=sink
                    type="text"
                    style=sink_position
                    aria-label="Typing input"
                    autocomplete="off"
                    {..leptos::attr::custom::custom_attribute("autocorrect", "off")}
                    autocapitalize="off"
                    spellcheck="false"
                    on:beforeinput=move |ev| controller.beforeinput(ev)
                    on:compositionstart=move |_| controller.compositionstart()
                    on:compositionend=move |ev| controller.compositionend(ev)
                />
                </Show>
            </div>
            {banner.map(|banner| view! { <div class="banner">{move || banner.run()}</div> })}
            <StatusLine session=session writing=writing save=save name=name />
        </main>
    }
}
