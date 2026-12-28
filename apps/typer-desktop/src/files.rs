//! Opening files, and importing and exporting Markdown, through the native file dialogs.

use std::{
    fs,
    path::{Path, PathBuf},
};

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use typer_core::format;

use crate::windows::{self, Windows};

const MARKDOWN: &[&str] = &["md", "markdown", "mdown", "txt"];

/// Opens each file in its own window. With none, or none that opens, shows the list.
pub fn open_paths(app: &AppHandle, paths: Vec<PathBuf>) {
    let mut opened = false;
    for path in paths {
        match app.state::<Windows>().folders().locate(&path) {
            Ok((folder, id)) => {
                windows::open_document(app, &folder, &id, false);
                opened = true;
            }
            Err(reason) => error(app, "open", &path, &reason),
        }
    }
    if !opened {
        windows::show_list(app);
    }
}

/// File → Open…
pub fn open(app: &AppHandle) {
    let handle = app.clone();
    app.dialog()
        .file()
        .add_filter("typer documents", &[format::EXTENSION])
        .pick_files(move |files| {
            let paths: Vec<PathBuf> = files
                .into_iter()
                .flatten()
                .filter_map(|file| file.into_path().ok())
                .collect();
            if !paths.is_empty() {
                open_paths(&handle, paths);
            }
        });
}

/// File → Import Markdown…: makes a new document in the library, and opens it.
pub fn import(app: &AppHandle) {
    let handle = app.clone();
    app.dialog()
        .file()
        .add_filter("Markdown", MARKDOWN)
        .pick_file(move |file| {
            let Some(path) = file.and_then(|file| file.into_path().ok()) else {
                return;
            };
            let library = handle.state::<Windows>().folders().library();
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let imported = fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|source| {
                    library
                        .import_markdown(&name, &source)
                        .map_err(|failure| failure.message)
                });
            match imported {
                Ok(id) => windows::open_document(&handle, &library, &id, false),
                Err(reason) => error(&handle, "import", &path, &reason),
            }
        });
}

/// File → Export as Markdown…: saves the document in the window being used, then writes it as
/// Markdown wherever is chosen.
pub fn export(app: &AppHandle) {
    let Some(window) = windows::focused(app) else {
        return;
    };
    let label = window.label().to_owned();
    let Some((folder, id)) = app.state::<Windows>().document(&label) else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let source = match windows::flush(&app, &label).await {
            Ok(()) => folder
                .export_markdown(id.as_str())
                .map_err(|failure| failure.message),
            Err(problem) => Err(problem),
        };
        let markdown = match source {
            Ok(markdown) => markdown,
            Err(reason) => return error(&app, "export", Path::new(id.as_str()), &reason),
        };
        let handle = app.clone();
        app.dialog()
            .file()
            .set_parent(&window)
            .add_filter("Markdown", &["md"])
            .set_file_name(format!("{id}.md"))
            .save_file(move |file| {
                let Some(path) = file.and_then(|file| file.into_path().ok()) else {
                    return;
                };
                if let Err(reason) = fs::write(&path, markdown) {
                    error(&handle, "export to", &path, &reason.to_string());
                }
            });
    });
}

fn error(app: &AppHandle, action: &str, path: &Path, reason: &str) {
    let name = path.file_name().unwrap_or(path.as_os_str());
    app.dialog()
        .message(reason)
        .title(format!("Can't {action} “{}”", name.to_string_lossy()))
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}
