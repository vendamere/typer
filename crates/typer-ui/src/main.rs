use leptos::prelude::*;
use typer_core::Document;
use typer_ui::backend::sample_document;
use typer_ui::{App, HttpBackend, Standalone};
use wasm_bindgen::JsValue;

fn main() {
    console_error_panic_hook::set_once();

    // `?sample` opens a long document with verbatim content, which can't be typed, for trying
    // out selection and paging without a server.
    let sample = window()
        .location()
        .search()
        .is_ok_and(|query| query == "?sample");
    // The desktop app has no backend until M4.
    let tauri =
        js_sys::Reflect::has(&window(), &JsValue::from_str("__TAURI_INTERNALS__")).unwrap_or(false);
    if sample {
        leptos::mount::mount_to_body(|| view! { <Standalone doc=sample_document() /> });
    } else if tauri {
        leptos::mount::mount_to_body(|| view! { <Standalone doc=Document::default() /> });
    } else {
        leptos::mount::mount_to_body(|| view! { <App backend=HttpBackend::default() /> });
    }
}
