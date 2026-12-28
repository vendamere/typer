//! Documents in folders: the library, and wherever else a file was opened from (DESIGN.md §4,
//! "Where documents live"). No Tauri here, so it is tested natively.
//!
//! Each folder is a store of its own, so a file opened from anywhere is edited in place, and a
//! conflict copy is saved beside it.

use std::{
    collections::HashMap,
    env, fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Instant, UNIX_EPOCH},
};

use serde::Serialize;
use typer_core::{Document, format, markdown};
use typer_store::{DocId, DocumentStore, FsStore, LeaseToken, Leases, StoreError, UserId, Version};

/// Why a command failed: a code the UI knows (the server's, DESIGN.md §5) and a message.
#[derive(Debug, Serialize)]
pub struct Failure {
    pub error: &'static str,
    pub message: String,
}

impl Failure {
    pub fn new(error: &'static str, message: impl ToString) -> Failure {
        Failure {
            error,
            message: message.to_string(),
        }
    }
}

impl From<StoreError> for Failure {
    fn from(error: StoreError) -> Failure {
        Failure::new(error.code(), error)
    }
}

type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug, Serialize)]
pub struct DocEntry {
    pub id: String,
    /// Milliseconds since the Unix epoch.
    pub modified: u64,
}

#[derive(Debug, Serialize)]
pub struct Loaded {
    pub content: String,
    pub version: String,
}

#[derive(Debug, Serialize)]
pub struct Claimed {
    pub lease: String,
    pub version: String,
}

/// The documents directly in one folder, and who is writing them.
#[derive(Debug)]
pub struct Folder {
    path: PathBuf,
    store: FsStore,
    leases: Leases,
    user: UserId,
}

impl Folder {
    fn new(path: PathBuf) -> Folder {
        Folder {
            store: FsStore::folder(&path),
            path,
            leases: Leases::default(),
            user: UserId::default_user(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> Result<Vec<DocEntry>> {
        let docs = self.store.list(&self.user)?;
        Ok(docs
            .into_iter()
            .map(|doc| DocEntry {
                id: doc.id.to_string(),
                modified: doc
                    .modified
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64),
            })
            .collect())
    }

    pub fn create(&self, id: &str, content: Option<&str>) -> Result<String> {
        let id = doc_id(id)?;
        let doc = content.map_or_else(|| Ok(Document::default()), parse)?;
        Ok(self.store.create(&self.user, &id, &doc)?.to_string())
    }

    pub fn load(&self, id: &str) -> Result<Loaded> {
        let loaded = self.store.load(&self.user, &doc_id(id)?)?;
        Ok(Loaded {
            content: loaded.text,
            version: loaded.version.to_string(),
        })
    }

    /// The document, if its version is no longer `version`.
    pub fn poll(&self, id: &str, version: &str) -> Result<Option<Loaded>> {
        let loaded = self.load(id)?;
        Ok((loaded.version != version).then_some(loaded))
    }

    /// Claims or renews the lease to write a document.
    pub fn claim(&self, id: &str, lease: Option<&str>, take_over: bool) -> Result<Claimed> {
        let id = doc_id(id)?;
        let token = lease.map(parse_lease).transpose()?;
        let version = self.store.load(&self.user, &id)?.version;
        let lease = self
            .leases
            .claim(&self.user, &id, token, take_over, Instant::now())
            .map_err(|_| Failure::new("leased", "the document is being written elsewhere"))?;
        Ok(Claimed {
            lease: lease.to_string(),
            version: version.to_string(),
        })
    }

    /// Saves over `version`. A save renews its lease.
    pub fn save(&self, id: &str, lease: &str, version: &str, content: &str) -> Result<String> {
        let id = doc_id(id)?;
        let token = parse_lease(lease)?;
        let expected =
            Version::parse(version).ok_or_else(|| Failure::new("bad_version", "not a version"))?;
        let doc = parse(content)?;
        self.leases
            .claim(&self.user, &id, Some(token), false, Instant::now())
            .map_err(|_| {
                Failure::new("lease_lost", "the document is now being written elsewhere")
            })?;
        Ok(self
            .store
            .save(&self.user, &id, &doc, &expected)?
            .to_string())
    }

    pub fn release(&self, id: &str, lease: &str) -> Result<()> {
        self.leases
            .release(&self.user, &doc_id(id)?, &parse_lease(lease)?);
        Ok(())
    }

    /// The document, as stored, in Markdown.
    pub fn export_markdown(&self, id: &str) -> Result<String> {
        Ok(markdown::export(&parse(&self.load(id)?.content)?))
    }

    /// Stores Markdown as a new document named after `name`, or `name 2`, … if that is taken.
    pub fn import_markdown(&self, name: &str, source: &str) -> Result<DocId> {
        // Some editors start a file with a byte order mark. It isn't text, and couldn't be deleted.
        let doc = markdown::import(source.strip_prefix('\u{feff}').unwrap_or(source));
        for n in 1.. {
            let id = import_name(name, n);
            match self.store.create(&self.user, &id, &doc) {
                Ok(_) => return Ok(id),
                Err(StoreError::AlreadyExists) => {}
                Err(error) => return Err(error.into()),
            }
        }
        unreachable!("some number is free")
    }
}

/// The folders in use. The same folder is always the same `Folder`, so its leases are shared.
#[derive(Debug)]
pub struct Folders {
    library: PathBuf,
    open: Mutex<HashMap<PathBuf, Arc<Folder>>>,
}

impl Folders {
    pub fn new(library: PathBuf) -> Folders {
        Folders {
            library,
            open: Mutex::default(),
        }
    }

    /// The folder the document list shows. It is made when first needed.
    pub fn library(&self) -> Arc<Folder> {
        // If it can't be made, listing or creating a document reports why.
        let _ = fs::create_dir_all(&self.library);
        self.folder(fs::canonicalize(&self.library).unwrap_or_else(|_| self.library.clone()))
    }

    /// The folder and name of the document in the file at `path`. Links are followed, so a
    /// file has one name however it is reached.
    pub fn locate(&self, path: &Path) -> std::result::Result<(Arc<Folder>, DocId), String> {
        let path = fs::canonicalize(path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => "there is no such file".to_owned(),
            _ => error.to_string(),
        })?;
        if !path.is_file() {
            return Err("it isn't a file".into());
        }
        let not_typer = || format!("it isn't a .{} file", format::EXTENSION);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(not_typer)?;
        let stem = name
            .strip_suffix(format::EXTENSION)
            .and_then(|name| name.strip_suffix('.'))
            .ok_or_else(not_typer)?;
        let id = DocId::new(stem).map_err(|error| error.to_string())?;
        let parent = path.parent().expect("a file is in a folder");
        Ok((self.folder(parent.to_owned()), id))
    }

    /// Where the document `id` of `folder` really is, if its file is a link to another.
    pub fn resolve(&self, folder: &Arc<Folder>, id: &DocId) -> (Arc<Folder>, DocId) {
        let file = folder.path.join(format!("{id}.{}", format::EXTENSION));
        self.locate(&file)
            .unwrap_or_else(|_| (Arc::clone(folder), id.clone()))
    }

    fn folder(&self, path: PathBuf) -> Arc<Folder> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = open
            .entry(path)
            .or_insert_with_key(|path| Arc::new(Folder::new(path.clone())));
        Arc::clone(folder)
    }
}

/// Where the library is: `~/Documents/typer`, or with `TYPER_DATA_DIR` set, the folder a
/// server with the same setting keeps the default user's documents in.
pub fn library_path(documents: Option<PathBuf>) -> PathBuf {
    match env::var_os("TYPER_DATA_DIR") {
        Some(dir) => PathBuf::from(dir).join(UserId::default_user().as_str()),
        None => documents
            .expect("set TYPER_DATA_DIR (or HOME) to choose where documents are stored")
            .join("typer"),
    }
}

fn doc_id(id: &str) -> Result<DocId> {
    DocId::new(id).map_err(|error| Failure::new("invalid_id", error))
}

fn parse(content: &str) -> Result<Document> {
    format::parse(content).map_err(|error| Failure::new("invalid_document", error))
}

fn parse_lease(lease: &str) -> Result<LeaseToken> {
    LeaseToken::parse(lease).ok_or_else(|| Failure::new("bad_lease", "not a lease token"))
}

/// The `n`th (from 1) name to try for a document imported from a file called `name`, changed
/// as little as a document's name needs.
fn import_name(name: &str, n: usize) -> DocId {
    let suffix = if n > 1 {
        format!(" {n}")
    } else {
        String::new()
    };
    let mut base: String = name
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    loop {
        if let Ok(id) = DocId::new(format!("{}{suffix}", base.trim())) {
            return id;
        }
        // Too long, or nothing left of it.
        if base.pop().is_none() {
            base = "imported".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = "typer 1\nHello\n";

    fn folders() -> (tempfile::TempDir, Folders) {
        let dir = tempfile::tempdir().unwrap();
        let folders = Folders::new(dir.path().join("library"));
        (dir, folders)
    }

    #[test]
    fn a_document_is_created_written_and_listed() {
        let (dir, folders) = folders();
        let library = folders.library();
        library.create("draft", None).unwrap();
        let claimed = library.claim("draft", None, false).unwrap();
        let version = library
            .save("draft", &claimed.lease, &claimed.version, HELLO)
            .unwrap();
        assert!(library.poll("draft", &version).unwrap().is_none());
        let polled = library.poll("draft", &claimed.version).unwrap().unwrap();
        assert_eq!((polled.content.as_str(), polled.version), (HELLO, version));
        assert_eq!(library.list().unwrap()[0].id, "draft");
        let file = dir.path().join("library/draft.typer");
        assert_eq!(fs::read_to_string(file).unwrap(), HELLO);
    }

    #[test]
    fn failures_have_the_codes_the_ui_knows() {
        let (_dir, folders) = folders();
        let library = folders.library();
        library.create("draft", Some(HELLO)).unwrap();
        let a = library.claim("draft", None, false).unwrap();
        let code = |failure: Failure| failure.error;
        assert_eq!(code(library.load("nope").unwrap_err()), "not_found");
        assert_eq!(code(library.load("../x").unwrap_err()), "invalid_id");
        let taken = library.create("draft", None).unwrap_err();
        assert_eq!(code(taken), "already_exists");
        let broken = library.create("b", Some("no header")).unwrap_err();
        assert_eq!(code(broken), "invalid_document");
        let leased = library.claim("draft", None, false).unwrap_err();
        assert_eq!(code(leased), "leased");
        let stale = Version::of(b"stale").to_string();
        let conflict = library.save("draft", &a.lease, &stale, HELLO).unwrap_err();
        assert_eq!(code(conflict), "conflict");
        library.claim("draft", None, true).unwrap();
        let lost = library
            .save("draft", &a.lease, &a.version, HELLO)
            .unwrap_err();
        assert_eq!(code(lost), "lease_lost");
    }

    #[test]
    fn a_released_lease_is_free() {
        let (_dir, folders) = folders();
        let library = folders.library();
        library.create("draft", None).unwrap();
        let a = library.claim("draft", None, false).unwrap();
        library.release("draft", &a.lease).unwrap();
        assert!(library.claim("draft", None, false).is_ok());
    }

    #[test]
    fn a_file_anywhere_is_edited_in_place() {
        let (dir, folders) = folders();
        let path = dir.path().join("Chapter 1.typer");
        fs::write(&path, HELLO).unwrap();
        let (folder, id) = folders.locate(&path).unwrap();
        assert_eq!(id.as_str(), "Chapter 1");
        let claimed = folder.claim(id.as_str(), None, false).unwrap();
        let new = "typer 1\nHello there\n";
        folder
            .save(id.as_str(), &claimed.lease, &claimed.version, new)
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), new);
    }

    #[test]
    fn a_file_is_the_same_document_however_it_is_reached() {
        let (dir, folders) = folders();
        folders.library().create("draft", None).unwrap();
        let file = dir.path().join("library/draft.typer");
        let link = dir.path().join("link.typer");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        for path in [&file, &link] {
            let (folder, id) = folders.locate(path).unwrap();
            assert!(Arc::ptr_eq(&folder, &folders.library()), "{path:?}");
            assert_eq!(id.as_str(), "draft");
        }
    }

    #[test]
    fn a_link_in_the_library_is_the_document_it_leads_to() {
        let (dir, folders) = folders();
        let library = folders.library();
        library.create("draft", None).unwrap();
        let original = dir.path().join("Novel.typer");
        fs::write(&original, HELLO).unwrap();
        std::os::unix::fs::symlink(&original, library.path().join("ch1.typer")).unwrap();

        let (folder, id) = folders.resolve(&library, &DocId::new("ch1").unwrap());
        let (located, located_id) = folders.locate(&original).unwrap();
        assert!(Arc::ptr_eq(&folder, &located));
        assert_eq!((id.as_str(), &id), ("Novel", &located_id));
        // Ordinary documents, and ones that don't exist, are where they say.
        for name in ["draft", "nope"] {
            let (folder, id) = folders.resolve(&library, &DocId::new(name).unwrap());
            assert!(Arc::ptr_eq(&folder, &library), "{name}");
            assert_eq!(id.as_str(), name);
        }
    }

    #[test]
    fn only_typer_files_are_opened() {
        let (dir, folders) = folders();
        for name in ["notes.md", "typer", "xtyper", ".typer"] {
            let path = dir.path().join(name);
            fs::write(&path, HELLO).unwrap();
            assert!(folders.locate(&path).is_err(), "{name}");
        }
        assert!(folders.locate(&dir.path().join("nope.typer")).is_err());
        assert!(folders.locate(dir.path()).is_err());
    }

    #[test]
    fn markdown_is_imported_under_a_free_name_and_exported() {
        let (_dir, folders) = folders();
        let library = folders.library();
        let source = "# Title\n\nSome **bold** and ~~struck~~ text.\n";
        let first = library.import_markdown("notes", source).unwrap();
        let second = library.import_markdown("notes", source).unwrap();
        assert_eq!((first.as_str(), second.as_str()), ("notes", "notes 2"));
        assert_eq!(library.export_markdown("notes").unwrap(), source);
    }

    #[test]
    fn an_imported_byte_order_mark_is_dropped() {
        let (_dir, folders) = folders();
        let library = folders.library();
        library.import_markdown("a", "# Title\n").unwrap();
        library.import_markdown("b", "\u{feff}# Title\n").unwrap();
        let content = |id| library.load(id).unwrap().content;
        assert_eq!(content("b"), content("a"));
    }

    #[test]
    fn imported_names_are_made_valid() {
        for (name, id) in [
            ("notes", "notes"),
            (" .notes ", "notes"),
            ("a:b", "a-b"),
            ("", "imported"),
            ("...", "imported"),
        ] {
            assert_eq!(import_name(name, 1).as_str(), id, "{name:?}");
        }
        assert_eq!(import_name("", 2).as_str(), "imported 2");
        let long = import_name(&"é".repeat(300), 12);
        assert!(long.as_str().ends_with("é 12"));
    }
}
