//! The typer desktop app: typer-ui in native windows, with documents in ordinary files
//! (DESIGN.md §6).

mod commands;
mod files;
mod folders;
mod menu;
mod windows;

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Mutex,
};

use tauri::{AppHandle, Manager, RunEvent, WindowEvent, generate_handler};

use crate::{
    folders::{Folders, library_path},
    windows::Windows,
};

/// The files to open once the app is ready, or `None` if it already is. Finder's arrive
/// before that when opening one starts the app.
struct Waiting(Mutex<Option<Vec<PathBuf>>>);

fn main() {
    let cwd = env::current_dir().unwrap_or_default();
    let paths = file_args(env::args_os(), &cwd);

    let mut builder = tauri::Builder::default();
    // In dev, the app would otherwise hand over to an installed one that is running.
    if !tauri::is_dev() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            let args = args.into_iter().map(OsString::from);
            // It may come while this one is still starting.
            open_when_ready(app, file_args(args, Path::new(&cwd)), false);
        }));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .manage(Waiting(Mutex::new(Some(paths))))
        .setup(|app| {
            let library = library_path(app.path().document_dir().ok());
            app.manage(Windows::new(Folders::new(library)));
            app.set_menu(menu::build(app.handle())?)?;
            Ok(())
        })
        .on_menu_event(menu::chosen)
        .on_window_event(|window, event| {
            let (app, label) = (window.app_handle(), window.label());
            match event {
                WindowEvent::Focused(true) => menu::focus_changed(app, label),
                WindowEvent::CloseRequested { api, .. }
                    if app.state::<Windows>().document(label).is_some() =>
                {
                    api.prevent_close();
                    windows::close(app, label);
                }
                WindowEvent::Destroyed => app.state::<Windows>().closed(label),
                _ => {}
            }
        })
        .invoke_handler(generate_handler![
            commands::list,
            commands::create,
            commands::load,
            commands::poll,
            commands::claim,
            commands::save,
            commands::release,
            commands::flushed,
        ])
        .build(tauri::generate_context!())
        .expect("error while starting typer");
    app.run(|app, event| match event {
        RunEvent::Ready => open_when_ready(app, Vec::new(), true),
        #[cfg(target_os = "macos")]
        RunEvent::Opened { urls } => {
            let paths = urls
                .iter()
                .filter_map(|url| url.to_file_path().ok())
                .collect();
            open_when_ready(app, paths, false);
        }
        _ => {}
    });
}

/// Opens files now, or when the app is ready. `ready` says that it is.
fn open_when_ready(app: &AppHandle, paths: Vec<PathBuf>, ready: bool) {
    let paths = {
        let waiting = app.state::<Waiting>();
        let mut waiting = waiting.0.lock().unwrap_or_else(|e| e.into_inner());
        match waiting.as_mut() {
            Some(earlier) => {
                earlier.extend(paths);
                if !ready {
                    return;
                }
                waiting.take().unwrap_or_default()
            }
            None => paths,
        }
    };
    files::open_paths(app, paths);
}

/// The files named on a command line, whose first argument is the program.
fn file_args(args: impl IntoIterator<Item = OsString>, cwd: &Path) -> Vec<PathBuf> {
    args.into_iter()
        .skip(1)
        // Older macOS versions start apps with `-psn_…`.
        .filter(|arg| !arg.to_string_lossy().starts_with('-'))
        .map(|arg| cwd.join(arg))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_files_relative_to_the_current_folder() {
        let args = ["typer", "-psn_0_1", "a.typer", "/tmp/b.typer"].map(OsString::from);
        assert_eq!(
            file_args(args, Path::new("/home")),
            [Path::new("/home/a.typer"), Path::new("/tmp/b.typer")]
        );
    }
}
