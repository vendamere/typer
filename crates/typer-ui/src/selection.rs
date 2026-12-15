//! Mapping the browser's selection to document positions.
//!
//! Every text span carries `data-b` (block) and `data-off` (char offset). DOM offsets count
//! UTF-16 units; rather than convert them, the text before a boundary is read back as a string
//! and its chars are counted.

use typer_core::{Pos, Range};
use wasm_bindgen::JsCast;
use web_sys::{Element, Node};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selected {
    Nothing,
    /// Something is selected, but none of it is document text (only blank lines, say).
    NoText,
    Text(Range),
}

/// What is selected within `root`.
pub fn selected(root: &Element) -> Selected {
    let Some(selection) = web_sys::window()
        .and_then(|window| window.get_selection().ok())
        .flatten()
    else {
        return Selected::Nothing;
    };
    if selection.is_collapsed() || selection.range_count() == 0 {
        return Selected::Nothing;
    }
    selection
        .get_range_at(0)
        .ok()
        .and_then(|range| to_core(root, &range))
        .map_or(Selected::NoText, Selected::Text)
}

/// The core range covered by a DOM range, or `None` if it covers no document text.
fn to_core(root: &Element, range: &web_sys::Range) -> Option<Range> {
    let spans = root.query_selector_all("span[data-b]").ok()?;
    let mut covered = (0..spans.length())
        .filter_map(|i| spans.item(i))
        .filter(|span| range.intersects_node(span).unwrap_or(false))
        .filter_map(|span| span.dyn_into::<Element>().ok());
    let first = covered.next()?;
    let last = covered.next_back().unwrap_or_else(|| first.clone());

    // A boundary outside its span (a triple-click ends on the next row, say) covers all of it.
    let start_node = range.start_container().ok()?;
    let mut start = position(&first)?;
    if first.contains(Some(&start_node)) {
        start.offset += chars_before(&first, &start_node, range.start_offset().ok()?)?;
    }
    let end_node = range.end_container().ok()?;
    let mut end = position(&last)?;
    end.offset += if last.contains(Some(&end_node)) {
        chars_before(&last, &end_node, range.end_offset().ok()?)?
    } else {
        last.text_content()?.chars().count()
    };
    (start < end).then(|| Range::new(start, end))
}

fn position(span: &Element) -> Option<Pos> {
    let number = |name| span.get_attribute(name)?.parse().ok();
    Some(Pos::new(number("data-b")?, number("data-off")?))
}

/// The number of chars in `span` before the DOM boundary `(node, offset)`.
fn chars_before(span: &Element, node: &Node, offset: u32) -> Option<usize> {
    let before = span.owner_document()?.create_range().ok()?;
    before.set_start(span, 0).ok()?;
    before.set_end(node, offset).ok()?;
    Some(String::from(before.to_string()).chars().count())
}
