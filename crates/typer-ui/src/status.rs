//! The status line.

use leptos::prelude::*;
use typer_core::Mode;

use crate::session::Session;

#[component]
pub fn StatusLine(session: RwSignal<Session>, writing: RwSignal<bool>) -> impl IntoView {
    let indicators = Memo::new(move |_| session.with(indicators));
    let info = Memo::new(move |_| session.with(info));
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

fn info(session: &Session) -> String {
    let page = session.page_number();
    let page = if session.is_live() {
        format!("p.{page}")
    } else {
        format!("p.{page}/{}", session.layout().page_count())
    };
    let words = session.words();
    let unit = if words == 1 { "word" } else { "words" };
    // The save state becomes real with autosave in M3; until then nothing is kept.
    format!("not saved · {page} · {} {unit}", grouped(words))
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
