//! The document list (`/`): every document, most recently changed first, and a line to name a
//! new one.

use leptos::{ev, prelude::*, task::spawn_local};
use wasm_bindgen::JsValue;

use crate::backend::{Backend, DocInfo};
use crate::route;

#[component]
pub fn DocumentList<B: Backend>(backend: B) -> impl IntoView {
    let docs = RwSignal::new(None::<Result<Vec<DocInfo>, String>>);
    let refresh = {
        let backend = backend.clone();
        move || {
            let backend = backend.clone();
            spawn_local(async move {
                let result = backend.list().await.map_err(|e| e.message());
                if !docs.is_disposed() {
                    docs.set(Some(result.map(|mut list| {
                        list.sort_by(|a, b| b.modified.total_cmp(&a.modified));
                        list
                    })));
                }
            });
        }
    };
    refresh();
    // The desktop app's list stays open beside the documents.
    let focus = window_event_listener(ev::focus, move |_| refresh());
    on_cleanup(move || focus.remove());

    let name = RwSignal::new(String::new());
    let error = RwSignal::new(None::<String>);
    let create = move |ev: ev::SubmitEvent| {
        ev.prevent_default();
        let id = name.get_untracked().trim().to_owned();
        if id.is_empty() {
            return;
        }
        let backend = backend.clone();
        spawn_local(async move {
            match backend.create(&id, None).await {
                Ok(_) => {
                    // The desktop app opens the document in its own window and keeps this page.
                    name.set(String::new());
                    error.set(None);
                    let _ = window().location().assign(&route::write_url(&id));
                }
                Err(e) => error.set(Some(e.message())),
            }
        });
    };

    let listing = move || match docs.get() {
        None => view! { <p class="dim">"loading…"</p> }.into_any(),
        Some(Err(e)) => view! { <p class="error">{e}</p> }.into_any(),
        Some(Ok(list)) if list.is_empty() => {
            view! { <p class="dim">"no documents yet"</p> }.into_any()
        }
        Some(Ok(list)) => view! {
            <ul>
                {list
                    .into_iter()
                    .map(|doc| {
                        let modified = js_sys::Date::new(&JsValue::from_f64(doc.modified));
                        view! {
                            <li>
                                <a class="name" href=route::write_url(&doc.id)>{doc.id.clone()}</a>
                                <span class="dim">{local_time(&modified, ':')}</span>
                                <a class="dim" href=route::view_url(&doc.id)>"view"</a>
                            </li>
                        }
                    })
                    .collect_view()}
            </ul>
        }
        .into_any(),
    };

    view! {
        <main class="documents">
            <h1>"typer"</h1>
            <form on:submit=create>
                <label>
                    "new document: "
                    <input
                        type="text"
                        bind:value=name
                        autofocus
                        autocomplete="off"
                        spellcheck="false"
                    />
                </label>
            </form>
            {move || error.get().map(|e| view! { <p class="error">{e}</p> })}
            {listing}
        </main>
    }
}

/// A date as local `YYYY-MM-DD HH:MM`, with `time_sep` between the hours and minutes.
pub fn local_time(date: &js_sys::Date, time_sep: char) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}{time_sep}{:02}",
        date.get_full_year(),
        date.get_month() + 1,
        date.get_date(),
        date.get_hours(),
        date.get_minutes()
    )
}
