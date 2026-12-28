//! Browser tests for the document page: autosave, leases, viewing and conflict copies, against
//! `MemoryBackend` with short timings. Run them with `just test-ui`.
#![cfg(target_arch = "wasm32")]

use std::time::Duration;

use leptos::prelude::*;
use leptos::task::tick;
use typer_core::format;
use typer_ui::backend::{Backend, MemoryBackend};
use typer_ui::{Access, DocumentPage, Timings};
use wasm_bindgen::JsCast;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};
use web_sys::{Element, HtmlElement, InputEventInit, KeyboardEventInit};

wasm_bindgen_test_configure!(run_in_browser);

/// Short enough to keep the tests quick, long enough to act before they fire.
const AUTOSAVE: Duration = Duration::from_millis(40);
/// Waits out an autosave and whatever follows it.
const SETTLE: u32 = 150;

struct Page {
    root: HtmlElement,
    mounted: Option<Box<dyn std::any::Any>>,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.mounted.take();
        self.root.remove();
    }
}

/// A backend holding one document named `id` (each test uses its own, because browser storage
/// is shared between tests).
fn backend(id: &str, body: &str) -> MemoryBackend {
    let doc = format::parse(&format!("{}\n{body}", format::HEADER)).unwrap();
    forget(id);
    MemoryBackend::with_document(id, &doc)
}

/// Clears what earlier runs left in browser storage.
fn forget(id: &str) {
    let window = window();
    let local = window.local_storage().unwrap().unwrap();
    local.remove_item(&format!("typer:draft:{id}")).unwrap();
    let session = window.session_storage().unwrap().unwrap();
    session.remove_item(&format!("typer:lease:{id}")).unwrap();
}

fn timings() -> Timings {
    Timings {
        autosave: AUTOSAVE,
        // Only where a test wants them: the tests below set what they need.
        heartbeat: Duration::from_secs(3600),
        poll: Duration::from_secs(3600),
    }
}

impl Page {
    async fn open(backend: &MemoryBackend, id: &str, access: Access, timings: Timings) -> Page {
        let root: HtmlElement = document().create_element("div").unwrap().unchecked_into();
        document().body().unwrap().append_child(&root).unwrap();
        let (backend, id) = (backend.clone(), id.to_owned());
        let handle = leptos::mount::mount_to(root.clone(), move || {
            view! { <DocumentPage backend=backend id=id access=access timings=timings /> }
        });
        let page = Page {
            root,
            mounted: Some(Box::new(handle)),
        };
        page.settle().await;
        page
    }

    async fn settle(&self) {
        for _ in 0..4 {
            tick().await;
        }
    }

    async fn wait(&self, ms: u32) {
        sleep(ms).await;
        self.settle().await;
    }

    fn find(&self, selector: &str) -> Option<Element> {
        self.root.query_selector(selector).unwrap()
    }

    fn text_of(&self, selector: &str) -> String {
        let list = self.root.query_selector_all(selector).unwrap();
        (0..list.length())
            .filter_map(|i| list.item(i).unwrap().text_content())
            .collect()
    }

    /// The document as shown.
    fn shown(&self) -> String {
        self.text_of(".row")
    }

    fn banner(&self) -> String {
        self.text_of(".banner")
    }

    fn status(&self) -> String {
        self.text_of(".status")
    }

    fn writable(&self) -> bool {
        self.find("input.sink").is_some()
    }

    async fn type_text(&self, text: &str) {
        let sink = self.find("input.sink").expect("the page is writable");
        for c in text.chars() {
            let init = InputEventInit::new();
            init.set_input_type("insertText");
            init.set_data(Some(&c.to_string()));
            init.set_bubbles(true);
            init.set_cancelable(true);
            let event =
                web_sys::InputEvent::new_with_event_init_dict("beforeinput", &init).unwrap();
            sink.dispatch_event(&event).unwrap();
            self.settle().await;
        }
    }

    async fn key(&self, key: &str) {
        let init = KeyboardEventInit::new();
        init.set_key(key);
        init.set_bubbles(true);
        init.set_cancelable(true);
        let event =
            web_sys::KeyboardEvent::new_with_keyboard_event_init_dict("keydown", &init).unwrap();
        let target: Element = document()
            .active_element()
            .unwrap_or_else(|| document().body().unwrap().into());
        target.dispatch_event(&event).unwrap();
        self.settle().await;
    }
}

async fn sleep(ms: u32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        window()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32)
            .unwrap();
    });
    wasm_bindgen_futures::JsFuture::from(promise).await.unwrap();
}

fn write() -> Access {
    Access::Write { take_over: false }
}

#[wasm_bindgen_test]
async fn writing_is_saved_after_a_pause() {
    let backend = backend("t-autosave", "Start.");
    let page = Page::open(
        &backend,
        "t-autosave",
        write(),
        Timings {
            // Long enough to see it waiting.
            autosave: Duration::from_millis(400),
            ..timings()
        },
    )
    .await;
    assert!(page.writable());
    assert!(
        page.status().contains("t-autosave · saved"),
        "{}",
        page.status()
    );

    page.type_text(" More").await;
    page.wait(50).await;
    assert!(
        page.status().contains("saving…"),
        "{} | stored: {:?}",
        page.status(),
        backend.text("t-autosave")
    );
    assert!(
        backend.text("t-autosave").unwrap().ends_with("Start.\n"),
        "not yet"
    );
    page.wait(600).await;
    assert_eq!(
        backend.text("t-autosave").unwrap(),
        format!("{}\nStart. More\n", format::HEADER)
    );
    assert!(page.status().contains("saved"), "{}", page.status());
}

#[wasm_bindgen_test]
async fn nothing_is_saved_until_something_changes() {
    let backend = backend("t-untouched", "Hand-written");
    let before = backend.claim("t-untouched", None, false).await.unwrap();
    backend.release("t-untouched", &before.lease);
    let page = Page::open(&backend, "t-untouched", write(), timings()).await;
    page.wait(SETTLE).await;
    let after = backend.load("t-untouched").await.unwrap();
    assert_eq!(
        after.version, before.version,
        "opening doesn't rewrite the file"
    );
    drop(page);
}

#[wasm_bindgen_test]
async fn a_viewing_page_ignores_every_key_but_paging() {
    let body: String = (0..60).map(|n| format!("paragraph {n}\n")).collect();
    let backend = backend("t-view", &body);
    let page = Page::open(&backend, "t-view", Access::View, timings()).await;
    assert!(!page.writable());
    assert!(page.find(".cursor").is_none());
    assert!(
        page.banner().contains("view only · write"),
        "{}",
        page.banner()
    );
    assert!(page.status().contains("view only"));

    let before = backend.text("t-view").unwrap();
    for key in ["a", "Enter", "Backspace", "Tab", "Escape", "w"] {
        page.key(key).await;
    }
    page.wait(SETTLE).await;
    assert_eq!(backend.text("t-view").unwrap(), before);

    page.key("ArrowLeft").await;
    assert!(
        page.status().contains("/"),
        "paging works: {}",
        page.status()
    );
}

#[wasm_bindgen_test]
async fn a_second_tab_opens_view_only_and_offers_to_take_over() {
    let backend = backend("t-leased", "Written elsewhere");
    backend.claim("t-leased", None, false).await.unwrap();
    let page = Page::open(&backend, "t-leased", write(), timings()).await;
    assert!(!page.writable());
    assert!(
        page.banner()
            .contains("being written elsewhere — view only · take over"),
        "{}",
        page.banner()
    );
    let link = page.find(".banner a").unwrap();
    assert_eq!(link.get_attribute("href").unwrap(), "/d/t-leased?take_over");
}

#[wasm_bindgen_test]
async fn taking_over_writes() {
    let backend = backend("t-take", "Text");
    let other = backend.claim("t-take", None, false).await.unwrap();
    let url = window().location().href().unwrap();
    let page = Page::open(
        &backend,
        "t-take",
        Access::Write { take_over: true },
        timings(),
    )
    .await;
    // Opening with `?take_over` replaces the URL, so that a reload doesn't take over again.
    window()
        .history()
        .unwrap()
        .replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url))
        .unwrap();
    assert!(page.writable());
    page.type_text("!").await;
    page.wait(SETTLE).await;
    assert!(backend.text("t-take").unwrap().contains("Text!"));
    let version = backend.load("t-take").await.unwrap().version;
    let refused = backend
        .save("t-take", &other.lease, &version, "typer 1\n")
        .await;
    assert!(refused.is_err(), "the other tab lost the lease");
}

#[wasm_bindgen_test]
async fn text_typed_after_a_take_over_is_kept_as_a_copy() {
    let backend = backend("t-lost", "Mine");
    let page = Page::open(&backend, "t-lost", write(), timings()).await;
    page.type_text(" unsaved").await;
    // Another tab takes over before the pause is up.
    backend.claim("t-lost", None, true).await.unwrap();
    page.wait(SETTLE).await;

    assert!(!page.writable());
    assert!(
        page.banner().contains("taken over elsewhere — view only"),
        "{}",
        page.banner()
    );
    let ids = backend.ids();
    assert_eq!(ids.len(), 2, "{ids:?}");
    let copy = ids
        .iter()
        .find(|id| id.starts_with("t-lost (conflict "))
        .unwrap();
    assert!(backend.text(copy).unwrap().contains("Mine unsaved"));
    assert!(page.banner().contains(copy.as_str()), "{}", page.banner());
    assert!(page.shown().contains("Mine"));
    assert!(
        !page.shown().contains("unsaved"),
        "the stored version is shown"
    );
}

#[wasm_bindgen_test]
async fn text_typed_over_a_change_made_elsewhere_is_kept_as_a_copy() {
    let backend = backend("t-conflict", "Mine");
    let page = Page::open(&backend, "t-conflict", write(), timings()).await;
    page.type_text(" too").await;
    backend.edit("t-conflict", "typer 1\nEdited in another editor\n");
    page.wait(SETTLE).await;

    assert!(!page.writable());
    assert!(
        page.banner()
            .contains("changed elsewhere — view only · write")
    );
    let copy = backend
        .ids()
        .into_iter()
        .find(|id| id.starts_with("t-conflict (conflict "))
        .unwrap();
    assert!(backend.text(&copy).unwrap().contains("Mine too"));
    assert!(page.shown().contains("Edited in another editor"));
    assert_eq!(
        backend.text("t-conflict").unwrap(),
        "typer 1\nEdited in another editor\n"
    );
}

#[wasm_bindgen_test]
async fn a_writer_with_nothing_unsaved_picks_up_a_change_made_elsewhere() {
    let backend = backend("t-pickup", "Before");
    let timings = Timings {
        heartbeat: Duration::from_millis(30),
        ..timings()
    };
    let page = Page::open(&backend, "t-pickup", write(), timings).await;
    backend.edit("t-pickup", "typer 1\nAfter\n");
    page.wait(SETTLE).await;
    assert!(page.shown().contains("After"), "{}", page.shown());
    assert!(page.writable());
    page.type_text("!").await;
    page.wait(SETTLE).await;
    assert_eq!(backend.text("t-pickup").unwrap(), "typer 1\nAfter!\n");
}

#[wasm_bindgen_test]
async fn a_viewer_picks_up_new_versions() {
    let backend = backend("t-poll", "First");
    let timings = Timings {
        poll: Duration::from_millis(30),
        ..timings()
    };
    let page = Page::open(&backend, "t-poll", Access::View, timings).await;
    backend.edit("t-poll", "typer 1\nSecond\n");
    page.wait(SETTLE).await;
    assert!(page.shown().contains("Second"), "{}", page.shown());
}

#[wasm_bindgen_test]
async fn text_kept_in_the_browser_is_resumed_when_it_carries_on() {
    let backend = backend("t-resume", "Saved");
    let version = backend.load("t-resume").await.unwrap().version;
    let draft = draft_json(&version, "typer 1\nSaved and then some\n");
    local_storage()
        .set_item("typer:draft:t-resume", &draft)
        .unwrap();

    let page = Page::open(&backend, "t-resume", write(), timings()).await;
    assert!(page.shown().contains("Saved and then some"));
    assert!(page.banner().contains("recovered"), "{}", page.banner());
    page.wait(SETTLE).await;
    assert_eq!(
        backend.text("t-resume").unwrap(),
        "typer 1\nSaved and then some\n"
    );
    assert!(
        local_storage()
            .get_item("typer:draft:t-resume")
            .unwrap()
            .is_none()
    );
}

#[wasm_bindgen_test]
async fn text_kept_in_the_browser_becomes_a_copy_when_the_server_moved_on() {
    let backend = backend("t-stale", "Old");
    let draft = draft_json("v-gone", "typer 1\nOld, continued offline\n");
    local_storage()
        .set_item("typer:draft:t-stale", &draft)
        .unwrap();

    let page = Page::open(&backend, "t-stale", write(), timings()).await;
    assert!(page.writable());
    assert!(page.shown().contains("Old"));
    let copy = backend
        .ids()
        .into_iter()
        .find(|id| id.starts_with("t-stale (conflict "))
        .unwrap();
    assert!(backend.text(&copy).unwrap().contains("continued offline"));
    assert!(page.banner().contains(copy.as_str()));
    assert!(
        local_storage()
            .get_item("typer:draft:t-stale")
            .unwrap()
            .is_none()
    );
}

#[wasm_bindgen_test]
async fn a_missing_document_says_so() {
    let backend = backend("t-exists", "");
    let page = Page::open(&backend, "t-missing", write(), timings()).await;
    assert!(
        page.text_of(".message")
            .contains("there is no document called “t-missing”"),
        "{}",
        page.text_of(".message")
    );
}

fn local_storage() -> web_sys::Storage {
    window().local_storage().unwrap().unwrap()
}

/// A draft as `storage` keeps it.
fn draft_json(base: &str, text: &str) -> String {
    serde_json::json!({ "base": base, "text": text }).to_string()
}

/// Asks the page to save everything, as the desktop app does before closing a window. Says
/// whether the page will answer.
fn flush() -> bool {
    handled("typer-flush")
}

/// Sends one of the desktop app's events, and says whether the page handled it.
fn handled(event: &str) -> bool {
    let init = web_sys::EventInit::new();
    init.set_cancelable(true);
    let event = web_sys::Event::new_with_event_init_dict(event, &init).unwrap();
    !window().dispatch_event(&event).unwrap()
}

/// Nothing saves by itself.
fn never() -> Timings {
    Timings {
        autosave: Duration::from_secs(3600),
        ..timings()
    }
}

#[wasm_bindgen_test]
async fn a_flush_saves_without_waiting_for_a_pause() {
    let backend = backend("flush", "One");
    let page = Page::open(
        &backend,
        "flush",
        Access::Write { take_over: false },
        never(),
    )
    .await;
    page.type_text(" two").await;
    assert!(flush());
    page.wait(SETTLE).await;
    assert_eq!(backend.flushes(), [Ok(())]);
    assert!(backend.text("flush").unwrap().contains("One two"));
}

#[wasm_bindgen_test]
async fn a_flush_with_nothing_unsaved_changes_nothing() {
    for access in [Access::View, Access::Write { take_over: false }] {
        let backend = backend("flush-clean", "One");
        let before = backend.load("flush-clean").await.unwrap();
        let page = Page::open(&backend, "flush-clean", access, never()).await;
        assert!(flush());
        page.wait(SETTLE).await;
        assert_eq!(backend.flushes(), [Ok(())]);
        assert_eq!(backend.load("flush-clean").await.unwrap(), before);
    }
}

#[wasm_bindgen_test]
async fn a_refused_flush_says_where_the_text_went() {
    let backend = backend("flush-conflict", "One");
    let page = Page::open(
        &backend,
        "flush-conflict",
        Access::Write { take_over: false },
        never(),
    )
    .await;
    page.type_text(" mine").await;
    backend.edit("flush-conflict", &format!("{}\nTheirs\n", format::HEADER));
    // The window loses focus as it closes, so a save is already on its way.
    let blur = web_sys::Event::new("blur").unwrap();
    window().dispatch_event(&blur).unwrap();
    assert!(flush());
    page.wait(SETTLE).await;
    let copy = backend
        .ids()
        .into_iter()
        .find(|id| id.contains("(conflict "))
        .expect("a conflict copy");
    assert!(backend.text(&copy).unwrap().contains("One mine"));
    let flushes = backend.flushes();
    assert_eq!(flushes.len(), 1);
    assert!(flushes[0].as_ref().unwrap_err().contains(&copy));
}

/// The desktop app opens a document afresh in its window unless the page can write it.
#[wasm_bindgen_test]
async fn only_a_page_that_can_write_says_so() {
    let write = Access::Write { take_over: false };
    let backend = backend("again", "One");
    let page = Page::open(&backend, "again", write, never()).await;
    assert!(handled("typer-write"));
    drop(page);

    let page = Page::open(&backend, "again", Access::View, never()).await;
    assert!(!handled("typer-write"), "view-only");
    drop(page);

    let page = Page::open(&backend, "nope", write, never()).await;
    assert!(!handled("typer-write"), "no such document");
    drop(page);
}
