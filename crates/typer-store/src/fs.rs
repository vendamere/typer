//! `FsStore`: documents as `.typer` files under `<root>/<user>/<id>.typer`, or directly in one
//! folder (`FsStore::folder`).

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use typer_core::{Document, format};

use crate::{DocId, DocSummary, DocumentStore, Loaded, StoreError, UserId, Version};

/// Stores documents as files. Each write goes to a temporary file in the same directory, which
/// is then renamed over the document, so a document is never seen half written.
///
/// Writes are serialized by a lock, and a save compares versions and renames inside it, so
/// two saves through one `FsStore` can never both succeed from the same version. Another
/// program writing the file at the instant between that comparison and the rename can still
/// be overwritten: no lock covers editors that know nothing of typer.
#[derive(Debug)]
pub struct FsStore {
    root: PathBuf,
    /// Files are directly in `root`, whoever the user is.
    flat: bool,
    write_lock: Mutex<()>,
}

impl FsStore {
    pub fn new(root: impl Into<PathBuf>) -> FsStore {
        FsStore {
            root: root.into(),
            flat: false,
            write_lock: Mutex::new(()),
        }
    }

    /// A store of the documents directly in `folder`, for one person's own files (the desktop
    /// app). Every user sees the same documents.
    pub fn folder(folder: impl Into<PathBuf>) -> FsStore {
        FsStore {
            flat: true,
            ..FsStore::new(folder)
        }
    }

    fn user_dir(&self, user: &UserId) -> PathBuf {
        if self.flat {
            self.root.clone()
        } else {
            self.root.join(user.as_str())
        }
    }

    fn path(&self, user: &UserId, id: &DocId) -> PathBuf {
        self.user_dir(user)
            .join(format!("{id}.{}", format::EXTENSION))
    }
}

impl DocumentStore for FsStore {
    fn list(&self, user: &UserId) -> Result<Vec<DocSummary>, StoreError> {
        let entries = match fs::read_dir(self.user_dir(user)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(StoreError::Io(error)),
        };
        let suffix = format!(".{}", format::EXTENSION);
        let mut docs = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(id) = name
                .to_str()
                .and_then(|name| name.strip_suffix(&suffix))
                .and_then(|stem| DocId::new(stem).ok())
            else {
                continue;
            };
            // Follows symlinks, so a linked document is listed and a dangling link isn't.
            let Ok(metadata) = fs::metadata(entry.path()) else {
                continue;
            };
            if metadata.is_file() {
                docs.push(DocSummary {
                    id,
                    modified: metadata.modified()?,
                });
            }
        }
        docs.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(docs)
    }

    fn create(&self, user: &UserId, id: &DocId, doc: &Document) -> Result<Version, StoreError> {
        let text = format::serialize(doc);
        let path = self.path(user, id);
        let _guard = crate::lock(&self.write_lock);
        fs::create_dir_all(self.user_dir(user))?;
        if fs::symlink_metadata(&path).is_ok() {
            return Err(StoreError::AlreadyExists);
        }
        write_atomically(&path, text.as_bytes(), None)?;
        Ok(Version::of(text.as_bytes()))
    }

    fn load(&self, user: &UserId, id: &DocId) -> Result<Loaded, StoreError> {
        let bytes = fs::read(self.path(user, id))?;
        let version = Version::of(&bytes);
        let text = String::from_utf8(bytes).map_err(|_| StoreError::NotText)?;
        Ok(Loaded { text, version })
    }

    fn save(
        &self,
        user: &UserId,
        id: &DocId,
        doc: &Document,
        expected: &Version,
    ) -> Result<Version, StoreError> {
        let text = format::serialize(doc);
        let path = self.path(user, id);
        let _guard = crate::lock(&self.write_lock);
        // Write next to the file a symlink points at, so the link stays a link.
        let target = if fs::symlink_metadata(&path)?.is_symlink() {
            fs::canonicalize(&path)?
        } else {
            path
        };
        let mut file = File::open(&target)?;
        let mut current = Vec::new();
        file.read_to_end(&mut current)?;
        let current_version = Version::of(&current);
        if current_version != *expected {
            return Err(StoreError::Conflict {
                current: current_version,
            });
        }
        if current == text.as_bytes() {
            return Ok(current_version);
        }
        write_atomically(&target, text.as_bytes(), Some(&file))?;
        Ok(Version::of(text.as_bytes()))
    }
}

/// Distinguishes temporary files written by the same process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `bytes` to a hidden temporary file beside `target`, flushes it to disk and renames it
/// over `target`, then flushes the directory so the rename survives a crash. The new file keeps
/// the permissions, and on macOS the Finder tags and the like, of the one it `replaces`.
fn write_atomically(target: &Path, bytes: &[u8], replaces: Option<&File>) -> io::Result<()> {
    let dir = target
        .parent()
        .expect("a document's path has a parent directory");
    let name = target
        .file_name()
        .expect("a document's path has a file name")
        .to_string_lossy();
    let temp = dir.join(format!(
        ".{name}.{}-{}.tmp",
        process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(bytes)?;
        if let Some(old) = replaces {
            file.set_permissions(old.metadata()?.permissions())?;
            copy_attributes(old, &file);
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, target)?;
        sync_dir(dir)
    })();
    if result.is_err() {
        // Gone already if only the directory sync failed.
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Copies what else belongs to a file rather than its content: the creation date, extended
/// attributes (Finder tags and comments) and access control list. Not every filesystem has
/// them, and failing to copy them is no reason not to save.
#[cfg(target_os = "macos")]
fn copy_attributes(from: &File, to: &File) {
    use std::{
        fs::FileTimes,
        os::{fd::AsRawFd, macos::fs::FileTimesExt},
        ptr,
    };

    if let Ok(created) = from.metadata().and_then(|metadata| metadata.created()) {
        let _ = to.set_times(FileTimes::new().set_created(created));
    }
    // SAFETY: both descriptors are open for the whole call, and the state may be null.
    unsafe {
        libc::fcopyfile(
            from.as_raw_fd(),
            to.as_raw_fd(),
            ptr::null_mut(),
            libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
        );
    }
}

#[cfg(not(target_os = "macos"))]
fn copy_attributes(_from: &File, _to: &File) {}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, thread};

    use typer_core::{Editor, InputEvent, StrikeConfig};

    use super::*;

    fn user() -> UserId {
        UserId::default_user()
    }

    fn id(name: &str) -> DocId {
        DocId::new(name).unwrap()
    }

    fn doc(text: &str) -> Document {
        let mut editor = Editor::new(Document::default(), StrikeConfig::default());
        editor.handle(InputEvent::Text(text.to_owned()));
        editor.document().clone()
    }

    fn store() -> (tempfile::TempDir, FsStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = FsStore::new(dir.path());
        (dir, store)
    }

    /// Everything in the user's directory, hidden files included.
    fn files(store: &FsStore) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(store.user_dir(&user()))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// The stored text of the default user's document `name`.
    fn text(store: &FsStore, name: &str) -> String {
        store.load(&user(), &id(name)).unwrap().text
    }

    #[test]
    fn a_created_document_loads_with_its_version() {
        let (_dir, store) = store();
        let version = store.create(&user(), &id("draft"), &doc("Hello")).unwrap();
        let loaded = store.load(&user(), &id("draft")).unwrap();
        assert_eq!(loaded.text, format::serialize(&doc("Hello")));
        assert_eq!(loaded.version, version);
        assert_eq!(files(&store), ["draft.typer"]);
    }

    #[test]
    fn a_folder_store_keeps_files_directly_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = FsStore::folder(dir.path());
        store.create(&user(), &id("draft"), &doc("Hello")).unwrap();
        assert!(dir.path().join("draft.typer").is_file());
        assert_eq!(store.list(&user()).unwrap()[0].id, id("draft"));
    }

    #[test]
    fn create_never_replaces_a_document() {
        let (_dir, store) = store();
        store.create(&user(), &id("draft"), &doc("first")).unwrap();
        assert!(matches!(
            store.create(&user(), &id("draft"), &doc("second")),
            Err(StoreError::AlreadyExists)
        ));
        assert!(text(&store, "draft").contains("first"));
    }

    #[test]
    fn a_save_from_the_current_version_replaces_the_document() {
        let (_dir, store) = store();
        let v1 = store.create(&user(), &id("draft"), &doc("one")).unwrap();
        let v2 = store.save(&user(), &id("draft"), &doc("two"), &v1).unwrap();
        assert_ne!(v1, v2);
        let loaded = store.load(&user(), &id("draft")).unwrap();
        assert_eq!(loaded.text, format::serialize(&doc("two")));
        assert_eq!(loaded.version, v2);
        assert_eq!(files(&store), ["draft.typer"], "no temporary file is left");
    }

    #[test]
    fn a_save_from_an_old_version_is_refused() {
        let (_dir, store) = store();
        let v1 = store.create(&user(), &id("draft"), &doc("one")).unwrap();
        let v2 = store.save(&user(), &id("draft"), &doc("two"), &v1).unwrap();
        match store.save(&user(), &id("draft"), &doc("three"), &v1) {
            Err(StoreError::Conflict { current }) => assert_eq!(current, v2),
            other => panic!("expected a conflict, got {other:?}"),
        }
        assert!(text(&store, "draft").contains("two"));
    }

    #[test]
    fn a_change_made_by_another_editor_is_a_conflict() {
        let (_dir, store) = store();
        let v1 = store.create(&user(), &id("draft"), &doc("one")).unwrap();
        fs::write(
            store.path(&user(), &id("draft")),
            "typer 1\nedited elsewhere\n",
        )
        .unwrap();
        assert!(matches!(
            store.save(&user(), &id("draft"), &doc("two"), &v1),
            Err(StoreError::Conflict { .. })
        ));
        assert!(text(&store, "draft").contains("edited elsewhere"));
    }

    #[test]
    fn saving_the_same_text_keeps_the_version() {
        let (_dir, store) = store();
        let v1 = store.create(&user(), &id("draft"), &doc("one")).unwrap();
        assert_eq!(
            store.save(&user(), &id("draft"), &doc("one"), &v1).unwrap(),
            v1
        );
    }

    #[test]
    fn only_one_of_two_saves_from_the_same_version_succeeds() {
        let (_dir, store) = store();
        let store = Arc::new(store);
        let v1 = store.create(&user(), &id("draft"), &doc("one")).unwrap();
        let saves: Vec<_> = (0..8)
            .map(|n| {
                let store = Arc::clone(&store);
                let v1 = v1.clone();
                thread::spawn(move || {
                    store.save(&user(), &id("draft"), &doc(&format!("save {n}")), &v1)
                })
            })
            .collect();
        let succeeded = saves
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(Result::is_ok)
            .count();
        assert_eq!(succeeded, 1);
    }

    #[test]
    fn missing_documents_are_not_found() {
        let (_dir, store) = store();
        assert!(matches!(
            store.load(&user(), &id("nope")),
            Err(StoreError::NotFound)
        ));
        assert!(matches!(
            store.save(&user(), &id("nope"), &doc("x"), &Version::of(b"")),
            Err(StoreError::NotFound)
        ));
    }

    #[test]
    fn a_file_that_is_not_utf8_is_reported() {
        let (_dir, store) = store();
        store.create(&user(), &id("draft"), &doc("x")).unwrap();
        fs::write(store.path(&user(), &id("draft")), b"typer 1\n\xff\n").unwrap();
        assert!(matches!(
            store.load(&user(), &id("draft")),
            Err(StoreError::NotText)
        ));
    }

    #[test]
    fn a_file_that_does_not_parse_still_loads() {
        let (_dir, store) = store();
        store.create(&user(), &id("draft"), &doc("x")).unwrap();
        fs::write(store.path(&user(), &id("draft")), "# Markdown\n").unwrap();
        assert_eq!(text(&store, "draft"), "# Markdown\n");
    }

    #[test]
    fn listing_shows_only_documents_sorted_by_name() {
        let (_dir, store) = store();
        assert_eq!(store.list(&user()).unwrap(), [], "no directory yet");
        store.create(&user(), &id("b"), &doc("x")).unwrap();
        store.create(&user(), &id("a"), &doc("x")).unwrap();
        let dir = store.user_dir(&user());
        fs::write(dir.join("notes.md"), "").unwrap();
        fs::write(dir.join(".b.typer.1-0.tmp"), "").unwrap();
        fs::write(dir.join(".hidden.typer"), "").unwrap();
        fs::create_dir(dir.join("folder.typer")).unwrap();
        let ids: Vec<_> = store
            .list(&user())
            .unwrap()
            .into_iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(ids, [id("a"), id("b")]);
    }

    #[test]
    fn users_have_separate_documents() {
        let (_dir, store) = store();
        let other = UserId::new("other").unwrap();
        store.create(&user(), &id("draft"), &doc("mine")).unwrap();
        assert_eq!(store.list(&other).unwrap(), []);
        assert!(matches!(
            store.load(&other, &id("draft")),
            Err(StoreError::NotFound)
        ));
        store.create(&other, &id("draft"), &doc("theirs")).unwrap();
        assert!(text(&store, "draft").contains("mine"));
    }

    #[cfg(unix)]
    #[test]
    fn saving_through_a_symlink_keeps_the_link() {
        let (dir, store) = store();
        let elsewhere = dir.path().join("elsewhere.typer");
        fs::write(&elsewhere, format::serialize(&doc("one"))).unwrap();
        fs::create_dir_all(store.user_dir(&user())).unwrap();
        std::os::unix::fs::symlink(&elsewhere, store.path(&user(), &id("linked"))).unwrap();

        let v1 = store.load(&user(), &id("linked")).unwrap().version;
        store
            .save(&user(), &id("linked"), &doc("two"), &v1)
            .unwrap();
        let link = store.path(&user(), &id("linked"));
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert!(fs::read_to_string(&elsewhere).unwrap().contains("two"));
        assert_eq!(files(&store), ["linked.typer"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn saving_keeps_tags_access_and_the_creation_date() {
        use std::{
            fs::FileTimes,
            os::macos::fs::FileTimesExt,
            process::Command,
            time::{Duration, SystemTime},
        };

        const TAGS: &str = "com.apple.metadata:_kMDItemUserTags";
        let (_dir, store) = store();
        let v1 = store.create(&user(), &id("draft"), &doc("one")).unwrap();
        let path = store.path(&user(), &id("draft"));
        let run = |program: &str, args: &[&str]| {
            let output = Command::new(program).args(args).arg(&path).output();
            let output = output.unwrap();
            assert!(output.status.success(), "{program}: {output:?}");
            String::from_utf8(output.stdout).unwrap()
        };
        run("/usr/bin/xattr", &["-w", TAGS, "red"]);
        run("/bin/chmod", &["+a", "everyone allow read"]);
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        File::open(&path)
            .unwrap()
            .set_times(FileTimes::new().set_created(created))
            .unwrap();

        store.save(&user(), &id("draft"), &doc("two"), &v1).unwrap();
        assert!(text(&store, "draft").contains("two"));
        assert_eq!(run("/usr/bin/xattr", &["-p", TAGS]).trim(), "red");
        assert!(run("/bin/ls", &["-le"]).contains("everyone allow read"));
        let metadata = fs::metadata(&path).unwrap();
        assert_eq!(metadata.created().unwrap(), created);
        let age = metadata.modified().unwrap().elapsed().unwrap_or_default();
        assert!(age < Duration::from_secs(60), "modified just now");
    }

    #[cfg(unix)]
    #[test]
    fn saving_keeps_the_file_permissions() {
        use std::{fs::Permissions, os::unix::fs::PermissionsExt};

        let (_dir, store) = store();
        let v1 = store.create(&user(), &id("draft"), &doc("one")).unwrap();
        let path = store.path(&user(), &id("draft"));
        fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
        store.save(&user(), &id("draft"), &doc("two"), &v1).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
