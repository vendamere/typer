use leptos::prelude::*;
use leptos::task::spawn_local;
use typer_core::Document;

use crate::backend::Backend;
use crate::writer::Writer;

/// Loads the document from `backend`, then opens it for writing.
#[component]
pub fn App<B: Backend + 'static>(backend: B) -> impl IntoView {
    let loaded = RwSignal::new(None::<Result<Document, String>>);
    spawn_local(async move {
        loaded.set(Some(backend.load().await));
    });
    move || {
        loaded.get().map(|result| match result {
            Ok(doc) => view! { <Writer doc=doc /> }.into_any(),
            Err(error) => view! { <p class="load-error">{error}</p> }.into_any(),
        })
    }
}
