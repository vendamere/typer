//! Browser tests for the DOM glue: selection ↔ document positions, and event handling.
//! Run them with `just test-ui`.
#![cfg(target_arch = "wasm32")]

use leptos::prelude::*;
use leptos::task::tick;
use typer_core::{Document, Pos, Range, format};
use typer_ui::Writer;
use typer_ui::selection::{Selected, selected};
use typer_ui::session::{COLUMNS, LINES_PER_PAGE, Session};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::{
    CompositionEventInit, Element, HtmlElement, HtmlInputElement, InputEventInit,
    KeyboardEventInit, Node,
};

wasm_bindgen_test_configure!(run_in_browser);

struct Screen {
    root: HtmlElement,
    /// Unmounts when dropped.
    mounted: Option<Box<dyn std::any::Any>>,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.mounted.take();
        self.root.remove();
        let _ = window()
            .get_selection()
            .unwrap()
            .unwrap()
            .remove_all_ranges();
    }
}

impl Screen {
    /// Opens a document given in the native format, without the header.
    async fn open(body: &str) -> Screen {
        let doc: Document = format::parse(&format!("{}\n{body}", format::HEADER)).unwrap();
        let root: HtmlElement = document().create_element("div").unwrap().unchecked_into();
        document().body().unwrap().append_child(&root).unwrap();
        let handle = leptos::mount::mount_to(root.clone(), move || {
            let session = RwSignal::new(Session::new(doc, COLUMNS, LINES_PER_PAGE));
            view! { <Writer session=session /> }
        });
        let screen = Screen {
            root,
            mounted: Some(Box::new(handle)),
        };
        screen.settle().await;
        screen
    }

    async fn settle(&self) {
        // One turn for the signals and one for the effects they schedule.
        tick().await;
        tick().await;
    }

    fn find(&self, selector: &str) -> Element {
        self.root.query_selector(selector).unwrap().expect(selector)
    }

    fn all(&self, selector: &str) -> Vec<Element> {
        let list = self.root.query_selector_all(selector).unwrap();
        (0..list.length())
            .map(|i| list.item(i).unwrap().unchecked_into())
            .collect()
    }

    fn text_of(&self, selector: &str) -> String {
        self.all(selector)
            .iter()
            .filter_map(|e| e.text_content())
            .collect()
    }

    fn sink(&self) -> HtmlInputElement {
        self.find("input.sink").unchecked_into()
    }

    fn selected(&self) -> Selected {
        selected(&self.find(".sheet"))
    }

    /// Selects between two DOM boundaries, moving focus out of the input as dragging does.
    fn select(&self, start: (&Node, u32), end: (&Node, u32)) {
        self.sink().blur().unwrap();
        let range = document().create_range().unwrap();
        range.set_start(start.0, start.1).unwrap();
        range.set_end(end.0, end.1).unwrap();
        let selection = window().get_selection().unwrap().unwrap();
        selection.remove_all_ranges().unwrap();
        selection.add_range(&range).unwrap();
    }

    /// Selects all of the span holding exactly `text`.
    fn select_span(&self, text: &str) {
        let span = self
            .all("span[data-b]")
            .into_iter()
            .find(|span| span.text_content().as_deref() == Some(text))
            .expect(text);
        let node = span.first_child().unwrap();
        self.select((&node, 0), (&node, text.encode_utf16().count() as u32));
    }

    /// Presses a key. Returns whether its default action was left to happen.
    async fn press(&self, key: &str, set: impl FnOnce(&KeyboardEventInit)) -> bool {
        let init = KeyboardEventInit::new();
        init.set_key(key);
        init.set_bubbles(true);
        init.set_cancelable(true);
        set(&init);
        let event =
            web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
        let target: Element = document()
            .active_element()
            .unwrap_or_else(|| document().body().unwrap().into());
        let allowed = target.dispatch_event(&event).unwrap();
        self.settle().await;
        allowed
    }

    async fn key(&self, key: &str) -> bool {
        self.press(key, |_| {}).await
    }

    /// Sends `beforeinput`. Returns whether its default action was left to happen.
    async fn input(&self, input_type: &str, data: &str) -> bool {
        let init = InputEventInit::new();
        init.set_input_type(input_type);
        init.set_data(Some(data));
        init.set_bubbles(true);
        init.set_cancelable(true);
        let event = web_sys::InputEvent::new_with_event_init_dict("beforeinput", &init).unwrap();
        let allowed = self.sink().dispatch_event(&event).unwrap();
        self.settle().await;
        allowed
    }

    async fn type_text(&self, text: &str) {
        for c in text.chars() {
            self.input("insertText", &c.to_string()).await;
        }
    }

    fn sink_has_focus(&self) -> bool {
        document().active_element() == Some(self.sink().into())
    }
}

/// Waits for timeouts that are already due.
async fn next_task() {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(promise).await.unwrap();
}

/// Every DOM boundary in the visible text, as `(node, UTF-16 offset, position)`.
fn boundaries(screen: &Screen) -> Vec<(Node, u32, Pos)> {
    let mut out = Vec::new();
    for span in screen.all("span[data-b]") {
        let number = |name| span.get_attribute(name).unwrap().parse::<usize>().unwrap();
        let (block, offset) = (number("data-b"), number("data-off"));
        let node = span.first_child().unwrap();
        let text = span.text_content().unwrap();
        let mut utf16 = 0;
        for (i, c) in text.chars().chain(['\0']).enumerate() {
            out.push((node.clone(), utf16, Pos::new(block, offset + i)));
            utf16 += c.len_utf16() as u32;
        }
    }
    out
}

#[wasm_bindgen_test]
async fn every_selection_maps_back_to_its_positions() {
    let screen = Screen::open(
        "plain *bold* ~struck~ _it_\n\
         >|# verbatim 🚆\n\
         >|second line\n\
         astral 𝔸𝔹 wide 日本 e\u{301} `[a](b)` end\n\
         \n\
         a paragraph long enough to wrap onto a second line of the seventy two column grid, \
         so that offsets carry over\n",
    )
    .await;
    let all = boundaries(&screen);
    assert!(all.len() > 100);
    for (i, start) in all.iter().enumerate() {
        for end in &all[i + 1..] {
            if end.2 <= start.2 {
                continue;
            }
            screen.select((&start.0, start.1), (&end.0, end.1));
            assert_eq!(
                screen.selected(),
                Selected::Text(Range::new(start.2, end.2))
            );
        }
    }
}

#[wasm_bindgen_test]
async fn boundaries_between_rows_cover_whole_spans() {
    let screen = Screen::open("one *two*\nthree\n").await;
    let rows = screen.all(".row");
    // A triple-click runs from the start of a row to the start of the next. The carriage is
    // row 20, so "one two" is row 18, above a blank row.
    screen.select((&rows[18], 0), (&rows[19], 0));
    assert_eq!(
        screen.selected(),
        Selected::Text(Range::new(Pos::new(0, 0), Pos::new(0, 7)))
    );
    screen.select((&rows[18], 0), (&rows[21], 0));
    assert_eq!(
        screen.selected(),
        Selected::Text(Range::new(Pos::new(0, 0), Pos::new(1, 5)))
    );
}

#[wasm_bindgen_test]
async fn a_selection_of_blank_rows_holds_no_text_and_strikes_nothing() {
    let screen = Screen::open("word\n").await;
    let rows = screen.all(".row");
    screen.select((&rows[2], 0), (&rows[5], 0));
    assert_eq!(screen.selected(), Selected::NoText);
    screen.key("Backspace").await;
    assert_eq!(screen.text_of(".row .struck"), "");
}

#[wasm_bindgen_test]
async fn the_input_has_focus_and_no_helpers() {
    let screen = Screen::open("").await;
    assert!(screen.sink_has_focus());
    let sink = screen.sink();
    for (name, value) in [
        ("autocorrect", "off"),
        ("autocapitalize", "off"),
        ("autocomplete", "off"),
        ("spellcheck", "false"),
    ] {
        assert_eq!(sink.get_attribute(name).as_deref(), Some(value), "{name}");
    }
    assert!(screen.all("[contenteditable]").is_empty());
}

#[wasm_bindgen_test]
async fn only_plain_text_is_typed_and_all_input_is_cancelled() {
    let screen = Screen::open("").await;
    assert!(!screen.input("insertText", "hi").await);
    for dropped in [
        "insertFromPaste",
        "insertFromDrop",
        "insertReplacementText",
        "insertFromComposition",
        "historyUndo",
        "deleteContentBackward",
        "insertLineBreak",
    ] {
        assert!(!screen.input(dropped, "no").await, "{dropped}");
    }
    assert_eq!(screen.text_of(".row"), "hi");
    assert!(screen.text_of(".status").contains("1 word"));
}

#[wasm_bindgen_test]
async fn a_composition_is_typed_when_it_ends() {
    let screen = Screen::open("").await;
    let init = CompositionEventInit::new();
    init.set_data("é");
    let event =
        web_sys::CompositionEvent::new_with_event_init_dict("compositionend", &init).unwrap();
    screen.sink().set_value("é");
    screen.sink().dispatch_event(&event).unwrap();
    screen.settle().await;
    assert_eq!(screen.text_of(".row"), "é");
    next_task().await;
    assert_eq!(screen.sink().value(), "");
}

#[wasm_bindgen_test]
async fn keys_of_an_input_method_are_left_alone() {
    let screen = Screen::open("one\n").await;
    for key in ["Enter", "Backspace", "Escape"] {
        assert!(
            screen.press(key, |init| init.set_is_composing(true)).await,
            "{key}"
        );
        assert!(
            screen.press(key, |init| init.set_key_code(229)).await,
            "{key}"
        );
    }
    assert_eq!(screen.text_of(".row"), "one");
    assert_eq!(screen.text_of(".row .struck"), "");
    assert_eq!(screen.text_of(".indicators"), "");
}

#[wasm_bindgen_test]
async fn a_selection_is_struck_once_however_long_the_key_is_held() {
    for key in ["Backspace", "Delete", "Enter"] {
        let screen = Screen::open("*first* words\nlast\n").await;
        screen.select_span("first");
        assert!(!screen.key(key).await, "{key}");
        for _ in 0..5 {
            screen.press(key, |init| init.set_repeat(true)).await;
        }
        assert_eq!(screen.text_of(".row .struck"), "first", "{key}");
        assert_eq!(screen.all(".row .struck").len(), 1, "{key}");
        assert!(screen.sink_has_focus(), "{key}");
        assert_eq!(screen.selected(), Selected::Nothing, "{key}");
    }
}

#[wasm_bindgen_test]
async fn typing_with_text_selected_types_at_the_end() {
    let screen = Screen::open("*first* words\n").await;
    screen.select_span("first");
    assert!(screen.key("x").await, "the key must still reach the input");
    assert!(screen.sink_has_focus());
    screen.type_text("x").await;
    assert_eq!(screen.text_of(".row"), "first wordsx");
}

#[wasm_bindgen_test]
async fn strike_commands_run_from_the_keyboard() {
    let screen = Screen::open("one two three\n").await;
    screen.key("Escape").await;
    assert_eq!(screen.text_of(".indicators"), "STRIKE _");
    screen.type_text("2").await;
    assert_eq!(screen.text_of(".indicators"), "STRIKE 2_");
    screen.type_text("w").await;
    assert_eq!(screen.text_of(".row .struck"), "two three");
    assert!(screen.text_of(".status").contains("1 word"));
}

#[wasm_bindgen_test]
async fn a_large_strike_waits_for_enter_with_selection_off() {
    let screen = Screen::open("*one*\ntwo\n").await;
    screen.key("Escape").await;
    screen.type_text("2p").await;
    assert_eq!(screen.text_of(".row .preview"), "onetwo");
    assert!(!screen.all("main.confirming").is_empty());
    assert!(screen.sink_has_focus());
    screen.select_span("one");
    screen.key("Enter").await;
    assert_eq!(screen.text_of(".row .struck"), "onetwo");
    assert!(screen.all("main.confirming").is_empty());
}

#[wasm_bindgen_test]
async fn cmd_backspace_strikes_nothing() {
    let screen = Screen::open("one two\n").await;
    assert!(
        !screen
            .press("Backspace", |init| init.set_meta_key(true))
            .await
    );
    assert_eq!(screen.text_of(".row .struck"), "");
}

#[wasm_bindgen_test]
async fn tab_types_eight_spaces_once_and_keeps_focus() {
    let screen = Screen::open("").await;
    assert!(!screen.key("Tab").await, "focus mustn't move");
    for _ in 0..3 {
        assert!(!screen.press("Tab", |init| init.set_repeat(true)).await);
    }
    assert_eq!(screen.text_of(".row"), "        ");
    assert!(screen.sink_has_focus());
}

#[wasm_bindgen_test]
async fn the_input_follows_the_cursor() {
    let screen = Screen::open("").await;
    let style = |selector| screen.find(selector).get_attribute("style").unwrap();
    assert!(style("input.sink").starts_with(&style(".cursor")));
    screen.type_text("some words ").await;
    assert!(style("input.sink").starts_with(&style(".cursor")));
    assert!(style("input.sink").contains("--column:11;--held:0"));
    // Holding a letter, it starts one column back so that its caret is still the cursor.
    screen.type_text("e").await;
    assert!(style("input.sink").contains("--column:11;--held:1"));
}

#[wasm_bindgen_test]
async fn the_input_holds_only_the_letter_just_typed() {
    let screen = Screen::open("").await;
    for (typed, held) in [("c", "c"), ("x", ""), ("e", "e"), (" ", ""), ("a", "a")] {
        screen.type_text(typed).await;
        assert_eq!(screen.sink().value(), held, "{typed:?}");
        let end = held.len() as u32;
        assert_eq!(screen.sink().selection_start().unwrap(), Some(end));
        assert_eq!(screen.sink().selection_end().unwrap(), Some(end));
    }
    screen.key("Backspace").await;
    assert_eq!(screen.sink().value(), "");
}

#[wasm_bindgen_test]
async fn a_chosen_accent_replaces_the_letter_just_typed() {
    for kind in ["insertText", "insertReplacementText"] {
        let screen = Screen::open("").await;
        screen.type_text("cafe").await;
        screen.sink().set_selection_range(0, 1).unwrap();
        assert!(!screen.input(kind, "é").await);
        assert_eq!(screen.text_of(".row"), "café", "{kind}");
        assert_eq!(screen.sink().value(), "");
    }
}

#[wasm_bindgen_test]
async fn other_replacements_never_rewrite() {
    let screen = Screen::open("").await;
    screen.type_text("cafe").await;
    screen.sink().set_selection_range(0, 1).unwrap();
    screen.input("insertReplacementText", "a").await;
    assert_eq!(screen.text_of(".row"), "cafe");
}

#[wasm_bindgen_test]
async fn an_accent_not_in_the_table_is_dropped() {
    for kind in ["insertText", "insertReplacementText"] {
        let screen = Screen::open("").await;
        screen.type_text("cafe").await;
        screen.sink().set_selection_range(0, 1).unwrap();
        assert!(!screen.input(kind, "ẹ").await);
        assert_eq!(screen.text_of(".row"), "cafe", "{kind}");
    }
}

/// Edit → Select All in the input selects the letter just typed, as an accent choice would.
#[wasm_bindgen_test]
async fn a_key_pressed_over_a_selection_in_the_input_types() {
    for typed in ["é", "e", "x"] {
        let screen = Screen::open("").await;
        screen.type_text("cafe").await;
        screen.sink().select();
        screen.key(typed).await;
        screen.type_text(typed).await;
        assert_eq!(screen.text_of(".row"), format!("cafe{typed}"));
    }
}

#[wasm_bindgen_test]
async fn a_dead_key_ends_the_chance_to_accent() {
    let screen = Screen::open("").await;
    screen.type_text("e").await;
    screen.press("Dead", |init| init.set_key_code(229)).await;
    assert_eq!(screen.sink().value(), "");
    screen.sink().set_selection_range(0, 0).unwrap();
    screen.input("insertText", "é").await;
    assert_eq!(screen.text_of(".row"), "eé");
}

fn composition(sink: &HtmlInputElement, name: &str, data: &str) {
    let init = CompositionEventInit::new();
    init.set_data(data);
    init.set_bubbles(true);
    let event = web_sys::CompositionEvent::new_with_event_init_dict(name, &init).unwrap();
    sink.dispatch_event(&event).unwrap();
}

/// The accent menu's arrow keys compose over the letter held.
#[wasm_bindgen_test]
async fn an_accent_chosen_with_the_arrows_replaces_the_letter() {
    let screen = Screen::open("").await;
    screen.type_text("cafe").await;
    screen.press("e", |init| init.set_repeat(true)).await;
    screen.sink().set_selection_range(0, 1).unwrap();
    composition(&screen.sink(), "compositionstart", "");
    screen
        .press("ArrowDown", |init| init.set_key_code(229))
        .await;
    composition(&screen.sink(), "compositionend", "é");
    screen.settle().await;
    assert_eq!(screen.text_of(".row"), "café");
}

/// Changing the input during a composition would abort it, so it is left alone until the
/// composition has finished.
#[wasm_bindgen_test]
async fn the_input_is_left_alone_during_a_composition() {
    let screen = Screen::open("").await;
    screen.type_text("x").await;
    composition(&screen.sink(), "compositionstart", "");
    screen.sink().set_value("´");
    screen.press("e", |init| init.set_key_code(229)).await;
    assert_eq!(screen.sink().value(), "´");
    screen.sink().set_value("é");
    composition(&screen.sink(), "compositionend", "é");
    screen.settle().await;
    assert_eq!(screen.text_of(".row"), "xé");
    assert_eq!(screen.sink().value(), "é", "not yet");
    next_task().await;
    assert_eq!(screen.sink().value(), "");
}

/// Only the mouse selects: Edit → Select All, then a strike key, would strike all on screen.
#[wasm_bindgen_test]
async fn only_the_mouse_can_select() {
    let screen = Screen::open("one\ntwo\n").await;
    let selectstart = |target: &web_sys::EventTarget| {
        let init = web_sys::EventInit::new();
        init.set_bubbles(true);
        init.set_cancelable(true);
        let event = web_sys::Event::new_with_event_init_dict("selectstart", &init).unwrap();
        target.dispatch_event(&event).unwrap()
    };
    let sheet = screen.find(".sheet");
    assert!(!selectstart(&sheet), "no button down");
    mouse(&sheet, "mousedown");
    assert!(selectstart(&sheet), "dragging");
    mouse(&sheet, "mouseup");
    assert!(!selectstart(&sheet), "button released");
    assert!(selectstart(&screen.sink()), "the input's own selection");
    // A context menu opens on the press, and the page never sees the release.
    mouse(&sheet, "mousedown");
    mouse(&sheet, "contextmenu");
    assert!(!selectstart(&sheet), "after a context menu");
    mouse(&sheet, "mousedown");
    screen.key("Shift").await;
    assert!(!selectstart(&sheet), "after a key");
}

/// An engine may send the held letter's repeats, and the menu's keys, as input-method keys.
#[wasm_bindgen_test]
async fn the_accent_menu_works_when_its_keys_belong_to_the_input_method() {
    let screen = Screen::open("").await;
    screen.type_text("cafe").await;
    screen
        .press("e", |init| {
            init.set_repeat(true);
            init.set_key_code(229);
        })
        .await;
    screen.press("2", |init| init.set_key_code(229)).await;
    screen
        .press("ArrowDown", |init| init.set_key_code(229))
        .await;
    assert_eq!(screen.sink().value(), "e");
    screen.sink().set_selection_range(0, 1).unwrap();
    screen.input("insertReplacementText", "é").await;
    assert_eq!(screen.text_of(".row"), "café");
}

/// The handlers read nothing but the event name, so a plain event stands in for a mouse event.
fn mouse(target: &web_sys::EventTarget, name: &str) {
    let init = web_sys::EventInit::new();
    init.set_bubbles(true);
    let event = web_sys::Event::new_with_event_init_dict(name, &init).unwrap();
    target.dispatch_event(&event).unwrap();
}

#[wasm_bindgen_test]
async fn an_accent_menu_closed_with_the_mouse_leaves_enter_and_esc_alone() {
    let screen = Screen::open("").await;
    screen.type_text("cafe").await;
    screen.press("e", |init| init.set_repeat(true)).await;
    mouse(&screen.find(".sheet"), "mousedown");
    mouse(&screen.find(".sheet"), "mouseup");
    screen.settle().await;
    screen.key("Enter").await;
    screen.type_text("zq").await;
    assert_eq!(screen.all(".row")[20].text_content().unwrap(), "zq");
    screen.key("Escape").await;
    assert_eq!(screen.text_of(".indicators"), "STRIKE _");
}

#[wasm_bindgen_test]
async fn a_modifier_pressed_during_a_held_key_changes_nothing() {
    let screen = Screen::open("word    \n").await;
    screen.key("Backspace").await;
    screen.key("Alt").await;
    for _ in 0..5 {
        screen
            .press("Backspace", |init| {
                init.set_repeat(true);
                init.set_alt_key(true);
            })
            .await;
    }
    assert_eq!(screen.text_of(".row .struck"), "");
    assert_eq!(screen.text_of(".row"), "word   ");
}

#[wasm_bindgen_test]
async fn esc_in_the_accent_menu_does_not_start_a_strike() {
    let screen = Screen::open("").await;
    screen.type_text("e").await;
    screen.press("e", |init| init.set_repeat(true)).await;
    assert!(!screen.key("Escape").await);
    assert_eq!(screen.text_of(".indicators"), "");
    screen.key("Escape").await;
    assert_eq!(screen.text_of(".indicators"), "STRIKE _");
}

#[wasm_bindgen_test]
async fn held_backspace_takes_out_spaces_and_stops_before_the_word() {
    let screen = Screen::open("word   \n").await;
    screen.key("Backspace").await;
    for _ in 0..8 {
        screen
            .press("Backspace", |init| init.set_repeat(true))
            .await;
    }
    assert_eq!(screen.text_of(".row"), "word");
    assert_eq!(screen.text_of(".row .struck"), "");
    screen.key("Backspace").await;
    assert_eq!(screen.text_of(".row .struck"), "d");
}

#[wasm_bindgen_test]
async fn backspace_takes_out_an_accidental_enter() {
    let screen = Screen::open("words\n").await;
    screen.key("Enter").await;
    screen.key("Backspace").await;
    for _ in 0..4 {
        screen
            .press("Backspace", |init| init.set_repeat(true))
            .await;
    }
    assert_eq!(screen.all(".row")[20].text_content().unwrap(), "words");
    assert_eq!(screen.text_of(".row .struck"), "");
    assert!(screen.sink_has_focus());
}

#[wasm_bindgen_test]
async fn paste_and_drop_are_blocked() {
    let screen = Screen::open("").await;
    for name in ["paste", "cut", "drop", "dragstart", "dragover"] {
        let init = web_sys::EventInit::new();
        init.set_bubbles(true);
        init.set_cancelable(true);
        let event = web_sys::Event::new_with_event_init_dict(name, &init).unwrap();
        assert!(!screen.sink().dispatch_event(&event).unwrap(), "{name}");
    }
}
