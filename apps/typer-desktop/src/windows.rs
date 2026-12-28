//! Windows: one for the document list, and one for each open document.
//!
//! The UI navigates with ordinary links (`/`, `/d/{id}`, `/v/{id}`). A link to anything but the
//! window's own document opens, or brings forward, the window for it instead.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use tauri::{
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    http::{HeaderValue, header::CONTENT_TYPE},
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tokio::{
    sync::{Mutex as AsyncMutex, oneshot},
    time::{sleep, timeout},
};
use typer_store::DocId;

use crate::folders::{Folder, Folders};

const LIST: &str = "list";

/// How long a page may take to save before its window is treated as stuck.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(5);

/// Asks the page to save everything. A page with a document handles the event and answers with
/// the `flushed` command; for any other there is nothing to save.
const FLUSH: &str = "if (window.dispatchEvent(new Event('typer-flush', { cancelable: true }))) \
     window.__TAURI_INTERNALS__.invoke('flushed', { problem: null });";

/// Asks the page whether it can write its document, for one that is opened again. A page that
/// can (or is still opening it) handles the event. Any other shows it view-only, or shows that
/// it is gone, and is sent to `url` to open it afresh.
fn write_again(url: &str) -> String {
    let url = serde_json::json!(url);
    format!(
        "if (window.dispatchEvent(new Event('typer-write', {{ cancelable: true }}))) \
         location.replace({url});"
    )
}

/// How often to look whether a window that is already closing has gone.
const CLOSE_CHECK: Duration = Duration::from_millis(20);

type Flushed = Result<(), String>;

struct DocWindow {
    folder: Arc<Folder>,
    id: DocId,
    /// The lease its page holds, given up when the window has gone.
    lease: Option<String>,
    /// Who is waiting for the page to save.
    flushing: Option<oneshot::Sender<Flushed>>,
    /// Held while the page saves, so that each request gets its own answer.
    flush_turn: Arc<AsyncMutex<()>>,
    closing: bool,
}

pub struct Windows {
    folders: Folders,
    docs: Mutex<HashMap<String, DocWindow>>,
    opened: AtomicUsize,
    quitting: AtomicBool,
}

/// What a link in the UI leads to.
#[derive(Debug, PartialEq, Eq)]
enum Target {
    List,
    Document { id: DocId, view: bool },
    Nothing,
}

impl Windows {
    pub fn new(folders: Folders) -> Windows {
        Windows {
            folders,
            docs: Mutex::default(),
            opened: AtomicUsize::new(0),
            quitting: AtomicBool::new(false),
        }
    }

    pub fn folders(&self) -> &Folders {
        &self.folders
    }

    fn docs(&self) -> MutexGuard<'_, HashMap<String, DocWindow>> {
        self.docs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The folder a window's documents are in, unless the window has gone.
    pub fn folder(&self, label: &str) -> Option<Arc<Folder>> {
        if label == LIST {
            return Some(self.folders.library());
        }
        self.document(label).map(|(folder, _)| folder)
    }

    /// The document a window shows, unless it is the list.
    pub fn document(&self, label: &str) -> Option<(Arc<Folder>, DocId)> {
        self.docs()
            .get(label)
            .map(|doc| (Arc::clone(&doc.folder), doc.id.clone()))
    }

    /// Remembers the lease a window's page was given, to give up when the window goes. If it
    /// went while the lease was being claimed, that is now.
    pub fn keep_lease(&self, label: &str, folder: &Folder, id: &str, lease: &str) {
        if let Some(doc) = self.docs().get_mut(label) {
            doc.lease = Some(lease.to_owned());
            return;
        }
        let _ = folder.release(id, lease);
    }

    pub fn flushed(&self, label: &str, result: Flushed) {
        let waiting = self
            .docs()
            .get_mut(label)
            .and_then(|doc| doc.flushing.take());
        if let Some(waiting) = waiting {
            let _ = waiting.send(result);
        }
    }

    /// A window has gone, perhaps before its page could give its lease up.
    pub fn closed(&self, label: &str) {
        if let Some(doc) = self.docs().remove(label)
            && let Some(lease) = doc.lease
        {
            let _ = doc.folder.release(doc.id.as_str(), &lease);
        }
    }

    /// The window for a document, by label, and whether it still has to be made.
    fn window_for(&self, folder: &Arc<Folder>, id: &DocId) -> (String, bool) {
        let mut docs = self.docs();
        let open = docs
            .iter()
            .find(|(_, doc)| Arc::ptr_eq(&doc.folder, folder) && doc.id == *id);
        if let Some((label, _)) = open {
            return (label.clone(), false);
        }
        let label = format!("doc-{}", self.opened.fetch_add(1, Ordering::Relaxed));
        docs.insert(
            label.clone(),
            DocWindow {
                folder: Arc::clone(folder),
                id: id.clone(),
                lease: None,
                flushing: None,
                flush_turn: Arc::default(),
                closing: false,
            },
        );
        (label, true)
    }

    /// Marks a window as closing. `false` if it already is, or has gone.
    fn begin_closing(&self, label: &str) -> bool {
        self.docs()
            .get_mut(label)
            .is_some_and(|doc| !std::mem::replace(&mut doc.closing, true))
    }

    /// Whether a window is closing, or `None` if it has gone.
    fn closing(&self, label: &str) -> Option<bool> {
        self.docs().get(label).map(|doc| doc.closing)
    }

    /// An open document that isn't in `done`.
    fn another(&self, done: &HashSet<String>) -> Option<String> {
        self.docs()
            .keys()
            .find(|label| !done.contains(*label))
            .cloned()
    }

    fn keep_open(&self, label: &str) {
        if let Some(doc) = self.docs().get_mut(label) {
            doc.closing = false;
        }
    }
}

/// Shows the document list.
pub fn show_list(app: &AppHandle) {
    if !bring_forward(app, LIST) {
        let folder = app.state::<Windows>().folders.library();
        build(app, LIST, "typer", "", &folder);
    }
}

/// Opens a document, or brings its window forward. `view` opens it view-only, but a window that
/// is already writing it carries on.
pub fn open_document(app: &AppHandle, folder: &Arc<Folder>, id: &DocId, view: bool) {
    let windows = app.state::<Windows>();
    let (label, new) = windows.window_for(folder, id);
    let page = if view { 'v' } else { 'd' };
    let name = utf8_percent_encode(id.as_str(), NON_ALPHANUMERIC);
    let url = format!("{page}/{name}");
    if !new {
        bring_forward(app, &label);
        if !view && let Some(window) = app.get_webview_window(&label) {
            let _ = window.eval(write_again(&format!("/{url}")));
        }
        return;
    }
    if !build(app, &label, id.as_str(), &url, folder) {
        windows.closed(&label);
    }
}

fn bring_forward(app: &AppHandle, label: &str) -> bool {
    let Some(window) = app.get_webview_window(label) else {
        return false;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    true
}

fn build(app: &AppHandle, label: &str, title: &str, url: &str, folder: &Folder) -> bool {
    // Tells the UI it is in the app, and tells apart unsaved text of documents with the same
    // name in different folders.
    let path = serde_json::json!(folder.path().to_string_lossy());
    let (handle, from) = (app.clone(), label.to_owned());
    let result = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(900.0, 700.0)
        .initialization_script(format!("window.__TYPER_FOLDER__ = {path};"))
        .on_navigation(move |url| navigate(&handle, &from, url))
        .on_web_resource_request(|request, response| {
            // Tauri goes by the extension, but a document's name can end in anything (`a.txt`).
            if !matches!(target(request.uri().path()), Target::Nothing) {
                let html = HeaderValue::from_static("text/html");
                response.headers_mut().insert(CONTENT_TYPE, html);
            }
        })
        .build();
    if let Err(error) = &result {
        eprintln!("typer: can't open a window: {error}");
    }
    result.is_ok()
}

/// Whether a window may follow a link itself. If not, the right window does.
fn navigate(app: &AppHandle, from: &str, url: &Url) -> bool {
    let windows = app.state::<Windows>();
    let current = windows.document(from);
    let target = target(url.path());
    let stays = match (&target, &current) {
        (Target::List, None) => true,
        (Target::Document { id, .. }, Some((_, current))) => id == current,
        _ => false,
    };
    if !stays {
        // Not from inside the webview's callback, which is waiting for the answer.
        let (app, folder) = (app.clone(), windows.folder(from));
        tauri::async_runtime::spawn(async move {
            match target {
                Target::List => show_list(&app),
                Target::Document { id, view } => {
                    if let Some(folder) = folder {
                        let (folder, id) = app.state::<Windows>().folders.resolve(&folder, &id);
                        open_document(&app, &folder, &id, view);
                    }
                }
                Target::Nothing => {}
            }
        });
    }
    stays
}

fn target(path: &str) -> Target {
    if path == "/" || path.is_empty() {
        return Target::List;
    }
    let (view, name) = match (path.strip_prefix("/d/"), path.strip_prefix("/v/")) {
        (Some(name), _) => (false, name),
        (_, Some(name)) => (true, name),
        _ => return Target::Nothing,
    };
    percent_decode_str(name)
        .decode_utf8()
        .ok()
        .and_then(|name| DocId::new(name).ok())
        .map_or(Target::Nothing, |id| Target::Document { id, view })
}

/// Has a window's page save everything, and waits for it.
pub async fn flush(app: &AppHandle, label: &str) -> Flushed {
    let windows = app.state::<Windows>();
    let turn = match windows.docs().get(label) {
        Some(doc) => Arc::clone(&doc.flush_turn),
        None => return Ok(()),
    };
    let _turn = turn.lock().await;
    let (sender, receiver) = oneshot::channel();
    match windows.docs().get_mut(label) {
        Some(doc) => doc.flushing = Some(sender),
        None => return Ok(()),
    }
    let Some(window) = app.get_webview_window(label) else {
        return Ok(());
    };
    window.eval(FLUSH).map_err(|error| error.to_string())?;
    match timeout(FLUSH_TIMEOUT, receiver).await {
        Ok(Ok(result)) => result,
        // The window went, and its text with it: whoever closed it had it saved.
        Ok(Err(_)) => Ok(()),
        Err(_) => Err("The window isn't answering, so its latest text may not be saved.".into()),
    }
}

/// Closes a document's window once its text is saved.
pub fn close(app: &AppHandle, label: &str) {
    let (app, label) = (app.clone(), label.to_owned());
    tauri::async_runtime::spawn(async move { save(&app, &label, true).await });
}

/// Quits once every document is saved. If one isn't and is to be kept open, so are the others.
pub fn quit(app: &AppHandle) {
    if app.state::<Windows>().quitting.swap(true, Ordering::AcqRel) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // Everything is saved before anything closes. Text can still be typed in one window
        // while another saves or asks, so each then closes as soon as it is saved once more.
        if save_all(&app, false).await && save_all(&app, true).await {
            app.exit(0);
        }
        app.state::<Windows>()
            .quitting
            .store(false, Ordering::Release);
    });
}

/// Saves every document, including any opened meanwhile, and closes them if `close`. Stops at
/// one that is to be kept open, and says whether there was none.
async fn save_all(app: &AppHandle, close: bool) -> bool {
    let mut done = HashSet::new();
    while let Some(label) = app.state::<Windows>().another(&done) {
        if !save(app, &label, close).await {
            return false;
        }
        done.insert(label);
    }
    true
}

/// Saves a window's text, and then closes it if `close`. If it can't be saved, says why and asks
/// whether to close the window anyway. `false` if it is to be kept open.
async fn save(app: &AppHandle, label: &str, close: bool) -> bool {
    let windows = app.state::<Windows>();
    if !windows.begin_closing(label) {
        // Already closing: what comes of that is the answer.
        while windows.closing(label) == Some(true) {
            sleep(CLOSE_CHECK).await;
        }
        return windows.closing(label).is_none();
    }
    let (close, keep) = match flush(app, label).await {
        Ok(()) => (close, false),
        Err(problem) => {
            let close = close_anyway(app, label, problem).await;
            (close, !close)
        }
    };
    match app.get_webview_window(label) {
        Some(window) if close => {
            let _ = window.destroy();
        }
        _ => windows.keep_open(label),
    }
    !keep
}

/// Says why a window's text wasn't saved, and asks whether to close it anyway.
async fn close_anyway(app: &AppHandle, label: &str, problem: String) -> bool {
    let (Some(window), Some((_, id))) = (
        app.get_webview_window(label),
        app.state::<Windows>().document(label),
    ) else {
        return true;
    };
    let _ = window.set_focus();
    let (sender, receiver) = oneshot::channel();
    app.dialog()
        .message(problem)
        .title(format!("“{id}” wasn't saved"))
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Close Anyway".into(),
            "Keep Open".into(),
        ))
        .parent(&window)
        .show(move |close| {
            let _ = sender.send(close);
        });
    receiver.await.unwrap_or(false)
}

/// The window being used.
pub fn focused(app: &AppHandle) -> Option<WebviewWindow> {
    app.webview_windows()
        .into_values()
        .find(|window| window.is_focused().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(id: &str, view: bool) -> Target {
        let id = DocId::new(id).unwrap();
        Target::Document { id, view }
    }

    #[test]
    fn links_lead_to_the_list_or_a_document() {
        assert_eq!(target("/"), Target::List);
        assert_eq!(target("/d/draft"), document("draft", false));
        assert_eq!(target("/v/Chapter%201"), document("Chapter 1", true));
        assert_eq!(target("/d/caf%C3%A9.txt"), document("café.txt", false));
        for path in ["/d/", "/d/a%2Fb", "/d/%FF", "/x", "/fonts/a.woff2"] {
            assert_eq!(target(path), Target::Nothing, "{path}");
        }
    }

    #[test]
    fn a_document_has_one_window_and_its_lease_goes_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let windows = Windows::new(Folders::new(dir.path().to_owned()));
        let (folder, id) = (windows.folders.library(), DocId::new("draft").unwrap());
        folder.create("draft", None).unwrap();

        let (label, new) = windows.window_for(&folder, &id);
        assert!(new);
        assert_eq!(windows.window_for(&folder, &id), (label.clone(), false));
        assert!(windows.begin_closing(&label));
        assert!(!windows.begin_closing(&label), "already closing");

        let claimed = folder.claim("draft", None, false).unwrap();
        windows.keep_lease(&label, &folder, "draft", &claimed.lease);
        assert!(folder.claim("draft", None, false).is_err());
        windows.closed(&label);
        assert!(folder.claim("draft", None, false).is_ok());
        assert!(windows.window_for(&folder, &id).1);
    }

    #[test]
    fn a_lease_claimed_as_its_window_closes_is_given_up() {
        let dir = tempfile::tempdir().unwrap();
        let windows = Windows::new(Folders::new(dir.path().to_owned()));
        let (library, id) = (windows.folders.library(), DocId::new("draft").unwrap());
        library.create("draft", None).unwrap();
        let (label, _) = windows.window_for(&library, &id);
        assert!(windows.folder(&label).is_some());

        windows.closed(&label);
        let late = library.claim("draft", None, false).unwrap();
        windows.keep_lease(&label, &library, "draft", &late.lease);
        assert!(library.claim("draft", None, false).is_ok());
        // Nor does anything else it asked for happen in the library instead.
        assert!(windows.folder(&label).is_none());
        assert!(windows.folder(LIST).is_some());
    }

    #[test]
    fn quitting_finds_documents_opened_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let windows = Windows::new(Folders::new(dir.path().to_owned()));
        let library = windows.folders.library();
        let mut done = HashSet::new();
        for name in ["a", "b"] {
            assert_eq!(windows.another(&done), None);
            let (label, _) = windows.window_for(&library, &DocId::new(name).unwrap());
            assert_eq!(windows.another(&done), Some(label.clone()));
            done.insert(label);
        }
        assert_eq!(windows.another(&done), None);
    }
}
