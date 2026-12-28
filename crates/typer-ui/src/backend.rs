//! Where documents come from and go to: the server (`HttpBackend`), the desktop app
//! (`TauriBackend`), or memory.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    future::Future,
    rc::Rc,
};

use serde::Deserialize;
use typer_core::{Document, format, markdown};

/// A document in the list.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DocInfo {
    pub id: String,
    /// Milliseconds since the Unix epoch.
    pub modified: f64,
}

/// A document's stored text (native format) and version.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Loaded {
    #[serde(rename = "content")]
    pub text: String,
    pub version: String,
}

/// A lease to write a document, and the document's version when it was claimed.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Claimed {
    pub lease: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendError {
    /// The server couldn't be reached.
    Offline,
    NotFound,
    InvalidName(String),
    AlreadyExists,
    /// Someone else holds the lease.
    Leased,
    /// The lease this save was made with was taken over.
    LeaseLost,
    /// The document changed since the version the save was based on.
    Conflict,
    /// Anything else the server refused, with its message.
    Rejected(String),
}

impl BackendError {
    /// The error a server or the desktop app reports as `code`, with its `message`.
    pub(crate) fn from_code(code: &str, message: String) -> BackendError {
        match code {
            "not_found" => BackendError::NotFound,
            "invalid_id" => BackendError::InvalidName(message),
            "already_exists" => BackendError::AlreadyExists,
            "leased" => BackendError::Leased,
            "lease_lost" => BackendError::LeaseLost,
            "conflict" => BackendError::Conflict,
            _ => BackendError::Rejected(message),
        }
    }

    pub fn message(&self) -> String {
        match self {
            BackendError::Offline => "can't reach the server".into(),
            BackendError::NotFound => "no such document".into(),
            BackendError::InvalidName(reason) => reason.clone(),
            BackendError::AlreadyExists => "a document with that name already exists".into(),
            BackendError::Leased => "being written elsewhere".into(),
            BackendError::LeaseLost => "taken over elsewhere".into(),
            BackendError::Conflict => "changed elsewhere".into(),
            BackendError::Rejected(message) => message.clone(),
        }
    }
}

/// The document API (DESIGN.md §5, "Server API").
pub trait Backend: Clone + 'static {
    fn list(&self) -> impl Future<Output = Result<Vec<DocInfo>, BackendError>>;

    /// Creates a document, empty or holding `text`. Returns its version.
    fn create(
        &self,
        id: &str,
        text: Option<&str>,
    ) -> impl Future<Output = Result<String, BackendError>>;

    fn load(&self, id: &str) -> impl Future<Output = Result<Loaded, BackendError>>;

    /// The document, if its version is no longer `version`.
    fn poll(
        &self,
        id: &str,
        version: &str,
    ) -> impl Future<Output = Result<Option<Loaded>, BackendError>>;

    /// Claims or renews the lease to write a document.
    fn claim(
        &self,
        id: &str,
        lease: Option<&str>,
        take_over: bool,
    ) -> impl Future<Output = Result<Claimed, BackendError>>;

    /// Saves `text` over `version`. Returns the new version.
    fn save(
        &self,
        id: &str,
        lease: &str,
        version: &str,
        text: &str,
    ) -> impl Future<Output = Result<String, BackendError>>;

    /// Gives up a lease, without waiting: it is sent as the page closes.
    fn release(&self, id: &str, lease: &str);

    /// What browser storage keeps a document's unsaved text and lease under. It has to tell
    /// apart documents with the same name in different places.
    fn storage_key(&self, id: &str) -> String {
        id.to_owned()
    }

    /// Answers a `typer-flush` event: everything is saved, or why it isn't. Only the desktop
    /// app sends one, before it closes a window or exports its document.
    fn flushed(&self, _result: Result<(), String>) {}
}

/// Keeps documents in memory, with versions and leases that behave like the server's (except
/// that leases never lapse). For the DOM tests; nothing survives a reload.
#[derive(Clone, Debug, Default)]
pub struct MemoryBackend {
    inner: Rc<RefCell<Memory>>,
}

#[derive(Debug, Default)]
struct Memory {
    docs: BTreeMap<String, Stored>,
    leases: HashMap<String, String>,
    counter: u64,
    flushed: Vec<Result<(), String>>,
}

#[derive(Clone, Debug)]
struct Stored {
    text: String,
    version: String,
    modified: f64,
}

impl Memory {
    fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }

    fn store(&mut self, id: &str, text: &str) -> String {
        let n = self.next();
        let version = format!("v{n}");
        self.docs.insert(
            id.to_owned(),
            Stored {
                text: text.to_owned(),
                version: version.clone(),
                modified: n as f64,
            },
        );
        version
    }
}

impl MemoryBackend {
    /// A backend holding one document.
    pub fn with_document(id: &str, doc: &Document) -> MemoryBackend {
        let backend = MemoryBackend::default();
        backend
            .inner
            .borrow_mut()
            .store(id, &format::serialize(doc));
        backend
    }

    /// The stored text of a document.
    pub fn text(&self, id: &str) -> Option<String> {
        self.inner.borrow().docs.get(id).map(|d| d.text.clone())
    }

    /// Changes a document as another editor would, giving it a new version.
    pub fn edit(&self, id: &str, text: &str) {
        self.inner.borrow_mut().store(id, text);
    }

    /// The answers to `typer-flush` so far.
    pub fn flushes(&self) -> Vec<Result<(), String>> {
        self.inner.borrow().flushed.clone()
    }

    /// The names of every document.
    pub fn ids(&self) -> Vec<String> {
        self.inner.borrow().docs.keys().cloned().collect()
    }
}

impl Backend for MemoryBackend {
    async fn list(&self) -> Result<Vec<DocInfo>, BackendError> {
        Ok(self
            .inner
            .borrow()
            .docs
            .iter()
            .map(|(id, d)| DocInfo {
                id: id.clone(),
                modified: d.modified,
            })
            .collect())
    }

    async fn create(&self, id: &str, text: Option<&str>) -> Result<String, BackendError> {
        if id.trim().is_empty() || id.contains('/') {
            return Err(BackendError::InvalidName("not a valid name".into()));
        }
        let text = text.map_or_else(|| format::serialize(&Document::default()), str::to_owned);
        format::parse(&text).map_err(|e| BackendError::Rejected(e.to_string()))?;
        let mut memory = self.inner.borrow_mut();
        if memory.docs.contains_key(id) {
            return Err(BackendError::AlreadyExists);
        }
        Ok(memory.store(id, &text))
    }

    async fn load(&self, id: &str) -> Result<Loaded, BackendError> {
        let memory = self.inner.borrow();
        let doc = memory.docs.get(id).ok_or(BackendError::NotFound)?;
        Ok(Loaded {
            text: doc.text.clone(),
            version: doc.version.clone(),
        })
    }

    async fn poll(&self, id: &str, version: &str) -> Result<Option<Loaded>, BackendError> {
        let loaded = self.load(id).await?;
        Ok((loaded.version != version).then_some(loaded))
    }

    async fn claim(
        &self,
        id: &str,
        lease: Option<&str>,
        take_over: bool,
    ) -> Result<Claimed, BackendError> {
        let mut memory = self.inner.borrow_mut();
        let version = memory
            .docs
            .get(id)
            .ok_or(BackendError::NotFound)?
            .version
            .clone();
        let holder = memory.leases.get(id).cloned();
        if holder.is_some() && holder.as_deref() != lease && !take_over {
            return Err(BackendError::Leased);
        }
        let lease = match lease {
            Some(lease) => lease.to_owned(),
            None => format!("lease{}", memory.next()),
        };
        memory.leases.insert(id.to_owned(), lease.clone());
        Ok(Claimed { lease, version })
    }

    async fn save(
        &self,
        id: &str,
        lease: &str,
        version: &str,
        text: &str,
    ) -> Result<String, BackendError> {
        format::parse(text).map_err(|e| BackendError::Rejected(e.to_string()))?;
        let mut memory = self.inner.borrow_mut();
        match memory.leases.get(id) {
            Some(holder) if holder != lease => return Err(BackendError::LeaseLost),
            Some(_) => {}
            None => {
                memory.leases.insert(id.to_owned(), lease.to_owned());
            }
        }
        let current = memory.docs.get(id).ok_or(BackendError::NotFound)?;
        if current.version != version {
            return Err(BackendError::Conflict);
        }
        Ok(memory.store(id, text))
    }

    fn release(&self, id: &str, lease: &str) {
        let mut memory = self.inner.borrow_mut();
        if memory.leases.get(id).map(String::as_str) == Some(lease) {
            memory.leases.remove(id);
        }
    }

    fn flushed(&self, result: Result<(), String>) {
        self.inner.borrow_mut().flushed.push(result);
    }
}

/// A few pages with every kind of content, for manual testing (`?sample`).
pub fn sample_document() -> Document {
    let mut source = include_str!("sample.md").to_owned();
    for n in 1..=24 {
        source += &format!(
            "\nFiller paragraph {n}. The platform was still slick and gleaming under the \
             lamps. She checked the board twice, but the last train had gone.\n"
        );
    }
    markdown::import(&source)
}
