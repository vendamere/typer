//! The status line.

use leptos::prelude::*;
use typer_core::Mode;

use crate::autosave::SaveState;
use crate::session::Session;

/// The most of a document name the status line shows.
const NAME_LEN: usize = 24;

#[component]
pub fn StatusLine(
    session: RwSignal<Session>,
    writing: RwSignal<bool>,
    save: Signal<SaveState>,
    name: Option<String>,
) -> impl IntoView {
    let indicators = Memo::new(move |_| session.with(indicators));
    // The name doesn't change, so it is shortened once rather than on every key.
    let name = name.map(|name| shortened(&name));
    let info =
        Memo::new(move |_| save.with(|save| session.with(|s| info(s, save, name.as_deref()))));
    let live = Memo::new(move |_| session.with(Session::is_live));
    view! {
        <footer class="status">
            <span class="indicators">{move || indicators.get()}</span>
            <span class="info" class:faded=move || writing.get() && live.get()>
                {move || info.get()}
            </span>
        </footer>
    }
}

fn indicators(session: &Session) -> String {
    let editor = session.editor();
    let mut out = String::new();
    if editor.bold() {
        out += "[B]";
    }
    if editor.italic() {
        out += "[I]";
    }
    if let Mode::StrikeCmd { count, preview } = editor.mode() {
        if !out.is_empty() {
            out += " ";
        }
        match (preview, count) {
            (Some(_), _) => out += "ENTER to strike · ESC to cancel",
            (None, Some(count)) => out += &format!("STRIKE {count}_"),
            (None, None) => out += "STRIKE _",
        }
    }
    out
}

/// `name` is shown as it is, so it should already be `shortened`.
fn info(session: &Session, save: &SaveState, name: Option<&str>) -> String {
    let page = session.page_number();
    let page = if session.is_live() {
        format!("p.{page}")
    } else {
        format!("p.{page}/{}", session.layout().page_count())
    };
    let words = session.words();
    let unit = if words == 1 { "word" } else { "words" };
    let name = name.map(|name| format!("{name} · ")).unwrap_or_default();
    format!(
        "{name}{} · {page} · {} {unit}",
        save.label(),
        grouped(words)
    )
}

/// A long name, cut short with an ellipsis.
fn shortened(name: &str) -> String {
    if name.chars().count() <= NAME_LEN {
        return name.to_owned();
    }
    let cut: String = name.chars().take(NAME_LEN - 1).collect();
    format!("{}…", cut.trim_end())
}

/// `1204` as `1,204`.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use typer_core::{Document, InputEvent};

    #[test]
    fn numbers_are_grouped_in_thousands() {
        for (n, text) in [
            (0, "0"),
            (999, "999"),
            (1204, "1,204"),
            (1234567, "1,234,567"),
        ] {
            assert_eq!(grouped(n), text);
        }
    }

    #[test]
    fn info_shows_the_name_and_save_state() {
        let s = Session::new(Document::default(), 72, 30);
        assert_eq!(
            info(&s, &SaveState::NotSaved, None),
            "not saved · p.1 · 0 words"
        );
        assert_eq!(
            info(&s, &SaveState::Saved, Some("draft")),
            "draft · saved · p.1 · 0 words"
        );
        let long = "a very long document name indeed";
        assert_eq!(shortened(long), "a very long document na…");
        assert_eq!(shortened(long).chars().count(), NAME_LEN);
    }

    #[test]
    fn indicators_show_styles_and_the_pending_command() {
        let mut s = Session::new(Document::default(), 72, 30);
        assert_eq!(indicators(&s), "");
        s.apply(InputEvent::ToggleBold);
        s.apply(InputEvent::ToggleItalic);
        assert_eq!(indicators(&s), "[B][I]");
        s.apply(InputEvent::Esc);
        assert_eq!(indicators(&s), "[B][I] STRIKE _");
        s.apply(InputEvent::Text("3".into()));
        assert_eq!(indicators(&s), "[B][I] STRIKE 3_");
    }
}
