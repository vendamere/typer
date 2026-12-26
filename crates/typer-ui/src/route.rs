//! The UI's pages: `/` lists documents, `/d/{id}` writes one, `/v/{id}` views one. Every
//! navigation is a full page load, so each page starts from what the server has.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    List,
    /// `?take_over` takes the lease from whoever holds it.
    Write {
        id: String,
        take_over: bool,
    },
    View {
        id: String,
    },
    NotFound,
}

/// The page for a location's path and query string (with or without its `?`).
pub fn route(path: &str, query: &str) -> Route {
    let take_over = query
        .trim_start_matches('?')
        .split('&')
        .any(|part| part == "take_over");
    let id = |encoded: &str| decode(encoded).filter(|id| !id.is_empty());
    if path == "/" || path.is_empty() {
        return Route::List;
    }
    if let Some(id) = path.strip_prefix("/d/").and_then(id) {
        return Route::Write { id, take_over };
    }
    if let Some(id) = path.strip_prefix("/v/").and_then(id) {
        return Route::View { id };
    }
    Route::NotFound
}

pub fn write_url(id: &str) -> String {
    format!("/d/{}", encode(id))
}

pub fn take_over_url(id: &str) -> String {
    format!("/d/{}?take_over", encode(id))
}

pub fn view_url(id: &str) -> String {
    format!("/v/{}", encode(id))
}

/// Percent-encodes everything but unreserved characters, so a name is one path segment.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Undoes percent-encoding. `None` if it isn't valid, or holds a `/`, so isn't one segment.
pub fn decode(s: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut rest = s.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let hex = [rest.next()?, rest.next()?];
            let hex = std::str::from_utf8(&hex).ok()?;
            bytes.push(u8::from_str_radix(hex, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    // A `/`, typed or encoded, would make it more than one segment.
    String::from_utf8(bytes).ok().filter(|s| !s.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_name_pages() {
        assert_eq!(route("/", ""), Route::List);
        assert_eq!(
            route("/d/draft", ""),
            Route::Write {
                id: "draft".into(),
                take_over: false
            }
        );
        assert_eq!(
            route("/d/draft", "?take_over"),
            Route::Write {
                id: "draft".into(),
                take_over: true
            }
        );
        assert_eq!(
            route("/v/Chapter%201", ""),
            Route::View {
                id: "Chapter 1".into()
            }
        );
        for path in ["/d/", "/d/a/b", "/d/a%2Fb", "/x", "/d/%zz", "/d/%e9"] {
            assert_eq!(route(path, ""), Route::NotFound, "{path}");
        }
    }

    #[test]
    fn names_round_trip_through_urls() {
        for id in [
            "draft",
            "Chapter 1",
            "café (conflict 2026-12-16 14.03) 2",
            "a?b#c%d&e",
        ] {
            let url = write_url(id);
            assert!(!url[3..].contains(['/', '?', '#', ' ']), "{url}");
            assert_eq!(
                route(&url, ""),
                Route::Write {
                    id: id.into(),
                    take_over: false
                }
            );
        }
        assert_eq!(view_url("a b"), "/v/a%20b");
        assert_eq!(take_over_url("a b"), "/d/a%20b?take_over");
    }
}
