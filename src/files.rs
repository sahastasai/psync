//! File identity for `#[psync::graph(owned_files)]`: two paths name one file when the operating
//! system says so, not when their text matches.
//!
//! A path is resolved once, when its region (or its loop) starts:
//! - an existing file is identified by its device and inode (Unix), which hard links share;
//! - every path also gets its resolved form: [`std::fs::canonicalize`] (symlinks followed) when it
//!   exists, else its parent's canonical form joined with its name (a file about to be created),
//!   else [`std::path::absolute`] (Rust 1.79; lexical, as a last resort).
//!
//! Two identities overlap when their inodes match, or when one resolved path contains the other.

extern crate std;

use std::path::{Path, PathBuf};

/// What a path names, as far as the file system can tell when it is resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileId {
    /// Device and inode of the file, when it exists (Unix only).
    pub inode: Option<(u64, u64)>,
    /// The path with symlinks and `.`/`..` resolved as far as possible.
    pub resolved: PathBuf,
}

impl FileId {
    /// Resolve `path` now.
    pub fn of(path: &dyn AsRef<Path>) -> Self {
        let path = path.as_ref();
        FileId {
            inode: inode(path),
            resolved: resolve(path),
        }
    }

    /// Whether the two may be one file, or one a directory containing the other.
    pub fn overlaps(&self, other: &Self) -> bool {
        let same_inode = self.inode.is_some() && self.inode == other.inode;
        same_inode || within(&self.resolved, &other.resolved)
    }
}

/// Whether one path is the other or under it.
fn within(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// Device and inode of an existing file.
#[cfg(unix)]
fn inode(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// No inode outside Unix: the resolved path decides.
#[cfg(not(unix))]
fn inode(_path: &Path) -> Option<(u64, u64)> {
    None
}

/// The canonical path, or the canonical parent joined with the name, or the absolute path.
fn resolve(path: &Path) -> PathBuf {
    std::fs::canonicalize(path)
        .or_else(|_| canonical_parent(path))
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

/// For a file not created yet: its directory resolved, then its name.
fn canonical_parent(path: &Path) -> std::io::Result<PathBuf> {
    let missing = || std::io::Error::from(std::io::ErrorKind::NotFound);
    let (parent, name) = (
        path.parent().ok_or_else(missing)?,
        path.file_name().ok_or_else(missing)?,
    );
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    Ok(std::fs::canonicalize(parent)?.join(name))
}

/// The gate's test under `owned_files`: whether `a` and `b` may be one file.
pub fn files_overlap(a: &dyn AsRef<Path>, b: &dyn AsRef<Path>) -> bool {
    FileId::of(a).overlaps(&FileId::of(b))
}

/// The gate's test under `path_text`: whether one path is the other or a directory that
/// contains it, after lexical normalization (`.` dropped). A function, not code in the
/// expansion, so that `cargo psync check` can name every comparison a gate makes.
pub fn paths_overlap(a: &dyn AsRef<Path>, b: &dyn AsRef<Path>) -> bool {
    let norm = |p: &dyn AsRef<Path>| -> PathBuf {
        p.as_ref()
            .components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .collect()
    };
    let (a, b) = (norm(a), norm(b));
    a.starts_with(&b) || b.starts_with(&a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(std::format!("psync-files-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn hard_links_and_symlinks_are_one_file() {
        let d = scratch("links");
        std::fs::write(d.join("a"), "x").unwrap();
        std::fs::hard_link(d.join("a"), d.join("hard")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(d.join("a"), d.join("soft")).unwrap();
        assert!(files_overlap(&d.join("a"), &d.join("hard")));
        #[cfg(unix)]
        assert!(files_overlap(&d.join("a"), &d.join("soft")));
        std::fs::write(d.join("b"), "y").unwrap();
        assert!(!files_overlap(&d.join("a"), &d.join("b")));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn new_files_and_directories_resolve_by_location() {
        let d = scratch("new");
        std::fs::create_dir(d.join("sub")).unwrap();
        // Not created yet: the same name in the same (resolved) directory.
        assert!(files_overlap(&d.join("sub/../new.txt"), &d.join("new.txt")));
        assert!(!files_overlap(&d.join("new.txt"), &d.join("other.txt")));
        // A directory contains what is under it.
        assert!(files_overlap(&d.join("sub"), &d.join("sub/x")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
