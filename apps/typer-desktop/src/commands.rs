//! The commands `TauriBackend` calls (`crates/typer-ui/src/tauri.rs`). Each acts on the folder
//! of the window that called it. They run off the main thread, since they read and write files.

use std::sync::Arc;

use tauri::{State, WebviewWindow, command};

use crate::{
    folders::{Claimed, DocEntry, Failure, Folder, Loaded},
    windows::Windows,
};

/// The folder of the window that called. It may have closed since.
fn folder(window: &WebviewWindow, windows: &Windows) -> Result<Arc<Folder>, Failure> {
    windows
        .folder(window.label())
        .ok_or_else(|| Failure::new("window_closed", "the window has closed"))
}

#[command(async)]
pub fn list(window: WebviewWindow, windows: State<Windows>) -> Result<Vec<DocEntry>, Failure> {
    folder(&window, &windows)?.list()
}

#[command(async)]
pub fn create(
    window: WebviewWindow,
    windows: State<Windows>,
    id: &str,
    content: Option<&str>,
) -> Result<String, Failure> {
    folder(&window, &windows)?.create(id, content)
}

#[command(async)]
pub fn load(window: WebviewWindow, windows: State<Windows>, id: &str) -> Result<Loaded, Failure> {
    folder(&window, &windows)?.load(id)
}

#[command(async)]
pub fn poll(
    window: WebviewWindow,
    windows: State<Windows>,
    id: &str,
    version: &str,
) -> Result<Option<Loaded>, Failure> {
    folder(&window, &windows)?.poll(id, version)
}

#[command(async)]
pub fn claim(
    window: WebviewWindow,
    windows: State<Windows>,
    id: &str,
    lease: Option<&str>,
    take_over: bool,
) -> Result<Claimed, Failure> {
    let folder = folder(&window, &windows)?;
    let claimed = folder.claim(id, lease, take_over)?;
    windows.keep_lease(window.label(), &folder, id, &claimed.lease);
    Ok(claimed)
}

#[command(async)]
pub fn save(
    window: WebviewWindow,
    windows: State<Windows>,
    id: &str,
    lease: &str,
    version: &str,
    content: &str,
) -> Result<String, Failure> {
    let folder = folder(&window, &windows)?;
    let saved = folder.save(id, lease, version, content);
    if saved.is_ok() {
        // Saving renews the lease.
        windows.keep_lease(window.label(), &folder, id, lease);
    }
    saved
}

#[command(async)]
pub fn release(
    window: WebviewWindow,
    windows: State<Windows>,
    id: &str,
    lease: &str,
) -> Result<(), Failure> {
    folder(&window, &windows)?.release(id, lease)
}

/// The page's answer to `windows::flush`.
#[command]
pub fn flushed(window: WebviewWindow, windows: State<Windows>, problem: Option<String>) {
    windows.flushed(window.label(), problem.map_or(Ok(()), Err));
}
