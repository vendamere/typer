use leptos::prelude::*;
use typer_ui::App;
use typer_ui::backend::MemoryBackend;

fn main() {
    console_error_panic_hook::set_once();

    // `?sample` opens a long document with verbatim content, which can't be typed, for trying
    // out selection and paging without a server.
    let sample = window()
        .location()
        .search()
        .is_ok_and(|query| query == "?sample");
    let backend = if sample {
        MemoryBackend::sample()
    } else {
        MemoryBackend::default()
    };
    leptos::mount::mount_to_body(move || view! { <App backend=backend /> });
}
