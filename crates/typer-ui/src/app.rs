use leptos::prelude::*;
use typer_core::Document;

use crate::backend::Backend;
use crate::document::{Access, DocumentPage};
use crate::list::DocumentList;
use crate::route::{Route, route};
use crate::session::{COLUMNS, LINES_PER_PAGE, Session};
use crate::writer::Writer;

/// The page for the current location.
#[component]
pub fn App<B: Backend>(backend: B) -> impl IntoView {
    let location = window().location();
    let path = location.pathname().unwrap_or_default();
    let query = location.search().unwrap_or_default();
    match route(&path, &query) {
        Route::List => view! { <DocumentList backend=backend /> }.into_any(),
        Route::Write { id, take_over } => view! {
            <DocumentPage backend=backend id=id access=Access::Write { take_over } />
        }
        .into_any(),
        Route::View { id } => {
            view! { <DocumentPage backend=backend id=id access=Access::View /> }.into_any()
        }
        Route::NotFound => view! {
            <div class="message">
                <p>"no such page"</p>
                <p><a href="/">"documents"</a></p>
            </div>
        }
        .into_any(),
    }
}

/// One document in memory, with nothing saved: `?sample`, and the desktop app until M4.
#[component]
pub fn Standalone(doc: Document) -> impl IntoView {
    let session = RwSignal::new(Session::new(doc, COLUMNS, LINES_PER_PAGE));
    view! { <Writer session=session /> }
}
