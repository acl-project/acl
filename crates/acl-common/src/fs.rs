// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    io::Write,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub fn write_atomic(path: impl AsRef<Path>, bytes: &[u8]) -> std::io::Result<()> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);

    let mut tmp_os_str = path.as_os_str().to_os_string();

    // Prevent interference caused by multiple processes or concurrent writes.
    tmp_os_str.push(format!(".tmp.{}.{seq}", std::process::id()));
    let tmp_path = std::path::PathBuf::from(tmp_os_str);

    let res = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// RAII guard that removes a temporary directory when dropped.
#[derive(Debug)]
pub struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    /// Takes ownership of an existing path so it is cleaned up on drop.
    pub fn from_path(path: PathBuf) -> Self {
        Self { path }
    }

    /// Creates a unique temporary directory under `parent`.
    pub fn create_in(parent: &Path, prefix: &str) -> std::io::Result<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);

        std::fs::create_dir_all(parent)?;
        let path = parent.join(format!(".{prefix}-{}-{seq}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;

        Ok(Self { path })
    }

    /// Creates a unique temporary directory under the system temp directory.
    pub fn create_in_temp(prefix: &str) -> std::io::Result<Self> {
        Self::create_in(&std::env::temp_dir(), prefix)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Validates that `path` is a non-empty relative path without `..`, root, or prefix components.
/// Performs purely lexical path-component inspection without touching the filesystem or resolving symlinks.
pub fn is_safe_relative_path(path: &Path) -> bool {
    let mut has_normal = false;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => has_normal = true,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    has_normal
}

// Packing symlinks into an archive is a bold move, and by bold I mean terrible.
/// Validates that a symlink or hardlink target inside an archive cannot escape the extraction root.
pub fn is_safe_link_target(entry_path: &Path, target: &Path, is_hard_link: bool) -> bool {
    if target.is_absolute() {
        return false;
    }

    let mut depth: usize = if is_hard_link {
        0
    } else {
        entry_path
            .parent()
            .map(|p| {
                p.components()
                    .filter(|c| matches!(c, Component::Normal(_)))
                    .count()
            })
            .unwrap_or(0)
    };

    for comp in target.components() {
        match comp {
            Component::Normal(_) => depth = depth.saturating_add(1),
            Component::CurDir => {}
            Component::ParentDir => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(name: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let id = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "acl_test_common_{}_{}_{}",
                name,
                std::process::id(),
                id
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("failed to create temp test dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn test_write_atomic_basic() {
        let temp = TempDirGuard::new("basic");
        let file_path = temp.path().join("test.txt");

        write_atomic(&file_path, b"hello atomic").expect("failed to write atomic");

        let content = fs::read(&file_path).expect("failed to read written file");
        assert_eq!(content, b"hello atomic");

        let leftover_tmp: Vec<_> = fs::read_dir(temp.path())
            .expect("failed to read temp dir")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(
            leftover_tmp.is_empty(),
            "unexpected leftover temp files: {leftover_tmp:?}"
        );
    }

    #[test]
    fn test_write_atomic_concurrent_same_path() {
        let temp = TempDirGuard::new("concurrent");
        let file_path = temp.path().join("shared.bin");

        let payloads: Vec<String> = (0..8)
            .map(|t| format!("worker-{t}-{}", "a".repeat(2048)))
            .collect();

        std::thread::scope(|scope| {
            for payload in &payloads {
                let path = file_path.clone();
                scope.spawn(move || {
                    for _ in 0..10 {
                        write_atomic(&path, payload.as_bytes())
                            .expect("concurrent write_atomic should succeed");
                    }
                });
            }
        });

        let final_content = fs::read_to_string(&file_path).expect("failed to read final file");
        assert!(
            payloads.contains(&final_content),
            "final content should match one complete payload without corruption"
        );

        let leftover_tmp: Vec<_> = fs::read_dir(temp.path())
            .expect("failed to read temp dir")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(
            leftover_tmp.is_empty(),
            "unexpected leftover temp files after concurrent writes: {leftover_tmp:?}"
        );
    }

    #[test]
    fn test_write_atomic_overwrite() {
        let temp = TempDirGuard::new("overwrite");
        let file_path = temp.path().join("test.txt");

        write_atomic(&file_path, b"initial").expect("failed initial write");
        write_atomic(&file_path, b"updated").expect("failed overwrite");

        let content = fs::read_to_string(&file_path).expect("failed to read");
        assert_eq!(content, "updated");
    }

    #[test]
    fn test_write_atomic_creates_parent_dirs() {
        let temp = TempDirGuard::new("nested");
        let file_path = temp.path().join("a").join("b").join("c").join("nested.txt");

        write_atomic(&file_path, b"nested content").expect("failed nested write");
        assert!(file_path.exists());
        let content = fs::read_to_string(&file_path).expect("failed to read");
        assert_eq!(content, "nested content");
    }

    #[test]
    fn test_write_atomic_when_target_has_tmp_extension() {
        let temp = TempDirGuard::new("tmp_ext");
        let file_path = temp.path().join("file.tmp");

        write_atomic(&file_path, b"temp data").expect("failed write to .tmp file");
        assert!(file_path.exists());
        let content = fs::read_to_string(&file_path).expect("failed to read");
        assert_eq!(content, "temp data");
    }
}
