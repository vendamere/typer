use leptos::prelude::*;
use typer_ui::backend::sample_document;
use typer_ui::{App, HttpBackend, Standalone, TauriBackend};

fn main() {
    console_error_panic_hook::set_once();

    // `?sample` opens a long document with verbatim content, which can't be typed, for trying
    // out selection and paging without a server.
    let sample = window()
        .location()
        .search()
        .is_ok_and(|query| query == "?sample");
    if sample {
        leptos::mount::mount_to_body(|| view! { <Standalone doc=sample_document() /> });
    } else if let Some(backend) = TauriBackend::detect() {
        leptos::mount::mount_to_body(|| view! { <App backend=backend /> });
    } else {
        leptos::mount::mount_to_body(|| view! { <App backend=HttpBackend::default() /> });
    }
}
