//! Where documents come from.

use std::future::Future;

use typer_core::{Document, markdown};

/// A source of documents. Saving arrives with autosave and the first persistent backend (M3).
pub trait Backend {
    fn load(&self) -> impl Future<Output = Result<Document, String>>;
}

/// Keeps nothing: the document is lost on reload.
#[derive(Clone, Debug, Default)]
pub struct MemoryBackend {
    document: Document,
}

impl MemoryBackend {
    pub fn new(document: Document) -> MemoryBackend {
        MemoryBackend { document }
    }

    /// A few pages with every kind of content, for manual testing.
    pub fn sample() -> MemoryBackend {
        let mut source = include_str!("sample.md").to_owned();
        for n in 1..=24 {
            source += &format!(
                "\nFiller paragraph {n}. The platform was still slick and gleaming under the \
                 lamps. She checked the board twice, but the last train had gone.\n"
            );
        }
        MemoryBackend::new(markdown::import(&source))
    }
}

impl Backend for MemoryBackend {
    async fn load(&self) -> Result<Document, String> {
        Ok(self.document.clone())
    }
}
