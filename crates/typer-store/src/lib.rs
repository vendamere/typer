//! Document storage: the `DocumentStore` trait and `FsStore`, the native filesystem
//! implementation (DESIGN.md §4 "Saving", §5 "Multi-user seams").
//!
//! Every call takes the user and the document, so accounts can be added without changing the
//! trait. A save names the version it was based on and is refused if the stored document has
//! changed since, whoever changed it.

use std::{
    fmt::{self, Write as _},
    io,
    sync::{Mutex, MutexGuard},
    time::SystemTime,
};

use sha2::{Digest, Sha256};
use typer_core::Document;

mod fs;
mod lease;

pub use fs::FsStore;
pub use lease::{LEASE_TTL, LeaseToken, Leased, Leases};

/// The longest name allowed, in bytes. Leaves room for the extension and a temporary file's
/// prefix and suffix within the usual 255-byte limit on a file name.
const MAX_NAME_LEN: usize = 200;

/// Who documents belong to. There is only `UserId::default_user()` until accounts exist.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct UserId(String);

impl UserId {
    pub fn new(id: impl Into<String>) -> Result<UserId, InvalidName> {
        let id = id.into();
        validate_name(&id)?;
        Ok(UserId(id))
    }

    pub fn default_user() -> UserId {
        UserId("default".to_owned())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A document's name, which is also its file name without the extension, so documents stay
/// recognisable when opened in another editor.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocId(String);

impl DocId {
    pub fn new(id: impl Into<String>) -> Result<DocId, InvalidName> {
        let id = id.into();
        validate_name(&id)?;
        Ok(DocId(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DocId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why a name can't be a `UserId` or `DocId`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidName {
    Empty,
    TooLong,
    /// It starts with a dot: hidden files (and `..`) are never documents, and temporary files
    /// are hidden.
    LeadingDot,
    /// It starts or ends with whitespace, which is easy to type by accident and hard to see.
    SurroundingWhitespace,
    /// It holds a path separator (`/`, `\`, or `:`, which the macOS Finder shows as `/`) or a
    /// control character.
    ForbiddenChar(char),
}

impl fmt::Display for InvalidName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InvalidName::Empty => write!(f, "a name can't be empty"),
            InvalidName::TooLong => write!(f, "a name can be at most {MAX_NAME_LEN} bytes"),
            InvalidName::LeadingDot => write!(f, "a name can't start with a dot"),
            InvalidName::SurroundingWhitespace => {
                write!(f, "a name can't start or end with whitespace")
            }
            InvalidName::ForbiddenChar(c) => write!(f, "a name can't contain {c:?}"),
        }
    }
}

impl std::error::Error for InvalidName {}

fn validate_name(name: &str) -> Result<(), InvalidName> {
    if name.is_empty() {
        return Err(InvalidName::Empty);
    }
    if name.len() > MAX_NAME_LEN {
        return Err(InvalidName::TooLong);
    }
    if name.starts_with('.') {
        return Err(InvalidName::LeadingDot);
    }
    if name.starts_with(char::is_whitespace) || name.ends_with(char::is_whitespace) {
        return Err(InvalidName::SurroundingWhitespace);
    }
    if let Some(c) = name
        .chars()
        .find(|&c| matches!(c, '/' | '\\' | ':') || c.is_control())
    {
        return Err(InvalidName::ForbiddenChar(c));
    }
    Ok(())
}

/// A stored document's version: the SHA-256 of its file's bytes, in lowercase hex. A document
/// changed by anything (typer or another editor) gets a new version.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version(String);

impl Version {
    pub fn of(bytes: &[u8]) -> Version {
        let digest = Sha256::digest(bytes);
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            write!(hex, "{byte:02x}").expect("writing to a String can't fail");
        }
        Version(hex)
    }

    /// A version as `as_str` writes it, or `None` if `hex` can't be one.
    pub fn parse(hex: &str) -> Option<Version> {
        is_lower_hex(hex, 64).then(|| Version(hex.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether `s` is exactly `len` lowercase hex digits.
fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Locks a mutex, ignoring poisoning: every holder leaves what it guards consistent, so a
/// panic elsewhere can't have corrupted it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A document in a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocSummary {
    pub id: DocId,
    pub modified: SystemTime,
}

/// A loaded document: the native-format text as stored, and its version. The text isn't
/// parsed here, so a file that doesn't parse can still be listed and its error reported by
/// whoever opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub text: String,
    pub version: Version,
}

#[derive(Debug)]
pub enum StoreError {
    NotFound,
    AlreadyExists,
    /// The document changed since the version the save was based on.
    Conflict {
        current: Version,
    },
    /// The file isn't UTF-8, so it can't be a typer document.
    NotText,
    Io(io::Error),
}

impl StoreError {
    /// The code the UI knows this error by (DESIGN.md §5, "Server API").
    pub fn code(&self) -> &'static str {
        match self {
            StoreError::NotFound => "not_found",
            StoreError::AlreadyExists => "already_exists",
            StoreError::Conflict { .. } => "conflict",
            StoreError::NotText => "not_text",
            StoreError::Io(_) => "internal",
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::NotFound => write!(f, "no such document"),
            StoreError::AlreadyExists => write!(f, "a document with that name already exists"),
            StoreError::Conflict { .. } => write!(f, "the document changed elsewhere"),
            StoreError::NotText => write!(f, "the file isn't UTF-8 text"),
            StoreError::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            StoreError::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> StoreError {
        match error.kind() {
            io::ErrorKind::NotFound => StoreError::NotFound,
            _ => StoreError::Io(error),
        }
    }
}

/// Where documents are kept. Calls block; async callers run them on a blocking thread.
pub trait DocumentStore: Send + Sync {
    /// The user's documents, sorted by name.
    fn list(&self, user: &UserId) -> Result<Vec<DocSummary>, StoreError>;

    /// Stores a new document. Fails with `AlreadyExists` rather than replace one.
    fn create(&self, user: &UserId, id: &DocId, doc: &Document) -> Result<Version, StoreError>;

    fn load(&self, user: &UserId, id: &DocId) -> Result<Loaded, StoreError>;

    /// Replaces a document, if it is still at `expected`. Returns the new version.
    fn save(
        &self,
        user: &UserId,
        id: &DocId,
        doc: &Document,
        expected: &Version,
    ) -> Result<Version, StoreError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_names_are_allowed() {
        for name in ["chapter-1", "Chapter 1", "notes.draft", "café", "a"] {
            assert!(DocId::new(name).is_ok(), "{name:?}");
        }
    }

    #[test]
    fn names_that_could_leave_the_directory_or_hide_are_refused() {
        for (name, error) in [
            ("", InvalidName::Empty),
            (".", InvalidName::LeadingDot),
            ("..", InvalidName::LeadingDot),
            (".hidden", InvalidName::LeadingDot),
            ("../escape", InvalidName::LeadingDot),
            ("a/b", InvalidName::ForbiddenChar('/')),
            ("a\\b", InvalidName::ForbiddenChar('\\')),
            ("a:b", InvalidName::ForbiddenChar(':')),
            ("a\0b", InvalidName::ForbiddenChar('\0')),
            ("a\nb", InvalidName::ForbiddenChar('\n')),
            (" a", InvalidName::SurroundingWhitespace),
            ("a ", InvalidName::SurroundingWhitespace),
        ] {
            assert_eq!(DocId::new(name), Err(error), "{name:?}");
        }
        assert_eq!(DocId::new("x".repeat(201)), Err(InvalidName::TooLong));
        assert!(DocId::new("x".repeat(200)).is_ok());
    }

    #[test]
    fn versions_are_sha256_hex() {
        let v = Version::of(b"abc");
        assert_eq!(
            v.as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(Version::parse(v.as_str()), Some(v));
        assert_eq!(Version::parse("abc"), None);
        assert_eq!(Version::parse(&"A".repeat(64)), None);
    }
}
