//! The menu bar. Edit has only Copy: typer has no undo, cut, paste or select all.

use tauri::{
    AppHandle, Manager, Wry,
    menu::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};

use crate::{
    files,
    windows::{self, Windows},
};

/// The items that need a document's window.
pub struct DocumentItems(MenuItem<Wry>);

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, text: &str, enabled: bool, keys: Option<&str>| {
        MenuItem::with_id(app, id, text, enabled, keys)
    };
    let line = || PredefinedMenuItem::separator(app);
    let export = item(
        "export",
        "Export as Markdown…",
        false,
        Some("Shift+CmdOrCtrl+E"),
    )?;
    app.manage(DocumentItems(export.clone()));
    let about = AboutMetadata {
        name: Some("typer".into()),
        version: Some(app.package_info().version.to_string()),
        ..AboutMetadata::default()
    };
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                "typer",
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(about))?,
                    &line()?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &PredefinedMenuItem::show_all(app, None)?,
                    &line()?,
                    // Not the system's Quit, which can't wait for documents to be saved.
                    &item("quit", "Quit typer", true, Some("CmdOrCtrl+Q"))?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "File",
                true,
                &[
                    &item("list", "Documents", true, Some("CmdOrCtrl+N"))?,
                    &item("open", "Open…", true, Some("CmdOrCtrl+O"))?,
                    &line()?,
                    &item("import", "Import Markdown…", true, None)?,
                    &export,
                    &line()?,
                    &PredefinedMenuItem::close_window(app, None)?,
                ],
            )?,
            &Submenu::with_items(app, "Edit", true, &[&PredefinedMenuItem::copy(app, None)?])?,
            &Submenu::with_items(
                app,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, None)?,
                    &PredefinedMenuItem::fullscreen(app, None)?,
                ],
            )?,
        ],
    )
}

pub fn chosen(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        "quit" => windows::quit(app),
        "list" => windows::show_list(app),
        "open" => files::open(app),
        "import" => files::import(app),
        "export" => files::export(app),
        _ => {}
    }
}

/// Another window is being used.
pub fn focus_changed(app: &AppHandle, label: &str) {
    let document = app.state::<Windows>().document(label).is_some();
    let _ = app.state::<DocumentItems>().0.set_enabled(document);
}
