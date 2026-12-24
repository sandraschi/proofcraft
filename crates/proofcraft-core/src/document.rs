//! The Lean file open in the editor: its text, where it lives, whether it is saved,
//! and a draft copy so that unsaved text survives a crash.

use std::path::{Path, PathBuf};

/// Files larger than this are refused: nobody writes a Lean proof of that size by hand.
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

const DRAFT_FILE: &str = "editor-draft.json";

/// What the audit has said about the text as it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AuditState {
    #[default]
    NotAudited,
    Passed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    path: Option<PathBuf>,
    text: String,
    /// The text as it is on disk (empty for a file never saved).
    saved: String,
    /// The file on disk uses Windows line ends. Inside, lines end with `\n` only.
    crlf: bool,
    audit: AuditState,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Draft {
    path: Option<PathBuf>,
    text: String,
}

impl Document {
    /// A new text that has no file yet.
    pub fn scratch() -> Self {
        Self {
            path: None,
            text: String::new(),
            saved: String::new(),
            crlf: false,
            audit: AuditState::NotAudited,
        }
    }

    /// A new text without a file that starts with `text`. Until it is edited there is
    /// nothing to save.
    pub fn with_text(text: &str) -> Self {
        Self {
            text: text.to_string(),
            saved: text.to_string(),
            ..Self::scratch()
        }
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let name = path.display();
        let meta = std::fs::metadata(path).map_err(|e| format!("Cannot open {name}: {e}"))?;
        if meta.len() > MAX_BYTES {
            return Err(format!(
                "{name} is larger than 5 MB. The editor does not open files of that size."
            ));
        }
        let bytes = std::fs::read(path).map_err(|e| format!("Cannot open {name}: {e}"))?;
        let raw = String::from_utf8(bytes)
            .map_err(|_| format!("{name} is not UTF-8 text, so it cannot be a Lean file."))?;
        let crlf = raw.contains("\r\n");
        let text = raw.replace("\r\n", "\n");
        Ok(Self {
            path: Some(path.to_path_buf()),
            saved: text.clone(),
            text,
            crlf,
            audit: AuditState::NotAudited,
        })
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The file's name, or `untitled.lean`.
    pub fn title(&self) -> String {
        self.path.as_deref().and_then(Path::file_name).map_or_else(
            || "untitled.lean".to_string(),
            |n| n.to_string_lossy().to_string(),
        )
    }

    /// The text differs from the file on disk.
    pub fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    pub fn audit(&self) -> AuditState {
        self.audit
    }

    /// Records what the audit said about the text as it is now.
    pub fn set_audit(&mut self, state: AuditState) {
        self.audit = state;
    }

    /// Takes in an edit. Any change makes the text "not audited" again. Returns
    /// whether the text changed.
    pub fn set_text(&mut self, text: &str) -> bool {
        let text = if text.contains('\r') {
            std::borrow::Cow::Owned(text.replace("\r\n", "\n"))
        } else {
            std::borrow::Cow::Borrowed(text)
        };
        if *text == self.text {
            return false;
        }
        self.text = text.into_owned();
        self.audit = AuditState::NotAudited;
        true
    }

    /// Writes the text to its file.
    pub fn save(&mut self) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return Err("This text has no file name yet. Use \"Save as\".".to_string());
        };
        self.write_to(&path)
    }

    fn write_to(&mut self, path: &Path) -> Result<(), String> {
        let on_disk = if self.crlf {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        write_whole(path, on_disk.as_bytes())?;
        self.saved = self.text.clone();
        Ok(())
    }

    /// Writes the text to `path`, which becomes the document's file.
    pub fn save_as(&mut self, path: &Path) -> Result<(), String> {
        self.write_to(path)?;
        self.path = Some(path.to_path_buf());
        Ok(())
    }

    /// The Lake project the file belongs to, if any: its libraries are what the text
    /// may import.
    pub fn project_dir(&self) -> Option<PathBuf> {
        self.path.as_deref().and_then(project_root)
    }

    /// Keeps a copy of unsaved text in `dir`. With nothing unsaved, removes the copy.
    pub fn store_draft(&self, dir: &Path) -> Result<(), String> {
        if !self.is_dirty() {
            Self::clear_draft(dir);
            return Ok(());
        }
        let draft = Draft {
            path: self.path.clone(),
            text: self.text.clone(),
        };
        let json =
            serde_json::to_vec(&draft).map_err(|e| format!("Cannot write the draft: {e}"))?;
        write_whole(&dir.join(DRAFT_FILE), &json)
    }

    /// The unsaved text kept by `store_draft`, as a document that still needs saving.
    pub fn restore_draft(dir: &Path) -> Option<Self> {
        let raw = std::fs::read(dir.join(DRAFT_FILE)).ok()?;
        let draft: Draft = serde_json::from_slice(&raw).ok()?;
        let mut doc = match &draft.path {
            Some(path) => Self::open(path).unwrap_or_else(|_| Self {
                path: Some(path.clone()),
                ..Self::scratch()
            }),
            None => Self::scratch(),
        };
        doc.set_text(&draft.text);
        doc.is_dirty().then_some(doc)
    }

    pub fn clear_draft(dir: &Path) {
        let _ = std::fs::remove_file(dir.join(DRAFT_FILE));
    }
}

/// The nearest folder at or above `file` that holds a Lake project.
pub fn project_root(file: &Path) -> Option<PathBuf> {
    file.ancestors()
        .skip(1)
        .find(|dir| dir.join("lakefile.toml").is_file() || dir.join("lakefile.lean").is_file())
        .map(Path::to_path_buf)
}

/// Writes a file so that a crash in the middle leaves the old content, not half of
/// the new one: the bytes go to a neighbour file that then takes the place.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let name = path.display();
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent).map_err(|e| format!("Cannot save {name}: {e}"))?;
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| format!("Cannot save {name}: it is not a file name."))?
        .to_string_lossy();
    let tmp = path.with_file_name(format!(
        ".{file_name}.{}.tmp",
        uuid::Uuid::new_v4().simple()
    ));
    let written = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Cannot save {name}: {e}"));
    }
    Ok(())
}

/// The first line (from 0) on which `word` stands, for messages such as
/// "`#eval`, line 12".
pub fn first_line_with(text: &str, word: &str) -> Option<usize> {
    text.lines().position(|line| line.contains(word))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("pc-doc-{}", uuid::Uuid::new_v4().simple()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, bytes).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_new_text_has_a_stand_in_name_and_nothing_to_save() {
        let doc = Document::scratch();
        assert_eq!(doc.title(), "untitled.lean");
        assert_eq!(doc.path(), None);
        assert!(!doc.is_dirty());
        assert_eq!(doc.audit(), AuditState::NotAudited);
    }

    #[test]
    fn a_starter_text_is_not_something_to_save_until_it_is_edited() {
        let tmp = TempDir::new();
        let mut doc = Document::with_text("example : True := trivial\n");
        assert_eq!(doc.text(), "example : True := trivial\n");
        assert_eq!(doc.title(), "untitled.lean");
        assert!(!doc.is_dirty());
        doc.store_draft(&tmp.0).unwrap();
        assert!(Document::restore_draft(&tmp.0).is_none());
        doc.set_text("example : True := by trivial\n");
        assert!(doc.is_dirty());
    }

    #[test]
    fn an_opened_file_is_clean_and_named_after_the_file() {
        let tmp = TempDir::new();
        let path = tmp.file("nesbitt.lean", "theorem t : True := trivial\n".as_bytes());
        let doc = Document::open(&path).unwrap();
        assert_eq!(doc.text(), "theorem t : True := trivial\n");
        assert_eq!(doc.title(), "nesbitt.lean");
        assert_eq!(doc.path(), Some(path.as_path()));
        assert!(!doc.is_dirty());
    }

    #[test]
    fn an_edit_makes_it_dirty_and_taking_it_back_makes_it_clean() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", b"abc\n");
        let mut doc = Document::open(&path).unwrap();
        assert!(doc.set_text("abcd\n"));
        assert!(doc.is_dirty());
        assert!(doc.set_text("abc\n"));
        assert!(!doc.is_dirty());
        assert!(!doc.set_text("abc\n"), "the same text is not a change");
    }

    #[test]
    fn any_edit_takes_the_audit_result_away() {
        let mut doc = Document::scratch();
        doc.set_text("theorem t : True := trivial\n");
        doc.set_audit(AuditState::Passed);
        doc.set_text("theorem t : True := trivial\n");
        assert_eq!(doc.audit(), AuditState::Passed, "nothing changed");
        doc.set_text("theorem t : True := sorry\n");
        assert_eq!(doc.audit(), AuditState::NotAudited);
    }

    #[test]
    fn saving_writes_the_file_and_leaves_nothing_else_behind() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", b"old\n");
        let mut doc = Document::open(&path).unwrap();
        doc.set_text("new ∧ better\n");
        doc.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "new ∧ better\n");
        assert!(!doc.is_dirty());
        let names: Vec<_> = std::fs::read_dir(&tmp.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["a.lean"], "a temporary file was left behind");
    }

    #[test]
    fn a_text_without_a_file_cannot_be_saved_without_a_name() {
        let mut doc = Document::scratch();
        doc.set_text("x");
        let err = doc.save().unwrap_err();
        assert!(err.contains("name"), "{err}");
    }

    #[test]
    fn save_as_gives_the_text_its_file() {
        let tmp = TempDir::new();
        let mut doc = Document::scratch();
        doc.set_text("def a := 1\n");
        let path = tmp.0.join("sub").join("new.lean");
        doc.save_as(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "def a := 1\n");
        assert_eq!(doc.title(), "new.lean");
        assert!(!doc.is_dirty());
    }

    #[test]
    fn windows_line_ends_are_hidden_inside_and_kept_on_disk() {
        let tmp = TempDir::new();
        let path = tmp.file("w.lean", b"a\r\nb\r\n");
        let mut doc = Document::open(&path).unwrap();
        assert_eq!(doc.text(), "a\nb\n");
        assert!(!doc.is_dirty());
        doc.set_text("a\nb\nc\n");
        doc.save().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\r\nb\r\nc\r\n");
    }

    #[test]
    fn unix_line_ends_stay_unix() {
        let tmp = TempDir::new();
        let path = tmp.file("u.lean", b"a\nb\n");
        let mut doc = Document::open(&path).unwrap();
        doc.set_text("a\nb\nc\n");
        doc.save().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\nb\nc\n");
    }

    #[test]
    fn a_file_that_is_not_text_is_refused_with_a_reason() {
        let tmp = TempDir::new();
        let path = tmp.file("bin.lean", &[0xff, 0xfe, 0x00, 0x41]);
        let err = Document::open(&path).unwrap_err();
        assert!(err.contains("UTF-8"), "{err}");
    }

    #[test]
    fn a_missing_file_is_refused_with_its_name() {
        let tmp = TempDir::new();
        let err = Document::open(&tmp.0.join("nothing.lean")).unwrap_err();
        assert!(err.contains("nothing.lean"), "{err}");
    }

    #[test]
    fn the_project_is_the_nearest_folder_with_a_lakefile() {
        let tmp = TempDir::new();
        tmp.file("proj/lakefile.toml", b"name = \"p\"\n");
        let deep = tmp.file("proj/P/Sub/a.lean", b"");
        assert_eq!(project_root(&deep), Some(tmp.0.join("proj")));
        let doc = Document::open(&deep).unwrap();
        assert_eq!(doc.project_dir(), Some(tmp.0.join("proj")));

        tmp.file("other/lakefile.lean", b"");
        let other = tmp.file("other/b.lean", b"");
        assert_eq!(project_root(&other), Some(tmp.0.join("other")));
    }

    #[test]
    fn a_file_outside_any_project_has_none() {
        let tmp = TempDir::new();
        let lonely = tmp.file("alone/a.lean", b"");
        // A lakefile somewhere above the temp folder would be someone else's project.
        if let Some(found) = project_root(&lonely) {
            assert!(!found.starts_with(&tmp.0), "{found:?}");
        }
        assert_eq!(Document::scratch().project_dir(), None);
    }

    #[test]
    fn unsaved_text_comes_back_from_the_draft() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", b"on disk\n");
        let drafts = tmp.0.join("drafts");
        let mut doc = Document::open(&path).unwrap();
        doc.set_text("on disk\nand typed since\n");
        doc.store_draft(&drafts).unwrap();

        let back = Document::restore_draft(&drafts).unwrap();
        assert_eq!(back.text(), "on disk\nand typed since\n");
        assert_eq!(back.path(), Some(path.as_path()));
        assert!(back.is_dirty(), "the restored text still needs saving");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "on disk\n");
    }

    #[test]
    fn a_draft_of_a_text_without_a_file_comes_back_too() {
        let tmp = TempDir::new();
        let mut doc = Document::scratch();
        doc.set_text("example : True := trivial\n");
        doc.store_draft(&tmp.0).unwrap();
        let back = Document::restore_draft(&tmp.0).unwrap();
        assert_eq!(back.text(), "example : True := trivial\n");
        assert_eq!(back.path(), None);
        assert!(back.is_dirty());
    }

    #[test]
    fn a_restored_draft_keeps_windows_line_ends_on_saving() {
        let tmp = TempDir::new();
        let path = tmp.file("w.lean", b"a\r\n");
        let mut doc = Document::open(&path).unwrap();
        doc.set_text("a\nb\n");
        doc.store_draft(&tmp.0.join("d")).unwrap();
        let mut back = Document::restore_draft(&tmp.0.join("d")).unwrap();
        back.save().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\r\nb\r\n");
    }

    #[test]
    fn nothing_unsaved_means_no_draft() {
        let tmp = TempDir::new();
        let path = tmp.file("a.lean", b"x\n");
        let mut doc = Document::open(&path).unwrap();
        doc.set_text("y\n");
        doc.store_draft(&tmp.0).unwrap();
        assert!(Document::restore_draft(&tmp.0).is_some());
        doc.save().unwrap();
        doc.store_draft(&tmp.0).unwrap();
        assert!(Document::restore_draft(&tmp.0).is_none());
    }

    #[test]
    fn a_broken_draft_file_is_ignored() {
        let tmp = TempDir::new();
        tmp.file(DRAFT_FILE, b"{ not json");
        assert!(Document::restore_draft(&tmp.0).is_none());
    }

    #[test]
    fn clearing_removes_the_draft() {
        let tmp = TempDir::new();
        let mut doc = Document::scratch();
        doc.set_text("x");
        doc.store_draft(&tmp.0).unwrap();
        Document::clear_draft(&tmp.0);
        assert!(Document::restore_draft(&tmp.0).is_none());
        Document::clear_draft(&tmp.0);
    }

    #[test]
    fn the_line_of_a_word_is_found() {
        let text = "import Mathlib\n\n-- note\n#eval 1\n#eval 2\n";
        assert_eq!(first_line_with(text, "#eval"), Some(3));
        assert_eq!(first_line_with(text, "import"), Some(0));
        assert_eq!(first_line_with(text, "#check"), None);
    }
}
