// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    fs,
    path::{Path, PathBuf},
};

use acl_common::fs::is_safe_filename;
use tracing::warn;

use crate::{CoreError, Result};

const JAR_SUFFIX: &str = ".jar";
const DISABLE_SUFFIX: &str = ".disabled";

struct ModName {
    display_name: String,
    /// Original jar file name without `.disabled` (e.g. `Sodium.JAR`).
    jar_name: String,
    enabled: bool,
}

impl ModName {
    fn parse(file_name: &str) -> Option<Self> {
        if !is_safe_filename(file_name) || file_name.starts_with('.') {
            return None;
        }

        let lower = file_name.to_ascii_lowercase();

        if lower.ends_with(JAR_SUFFIX) {
            let stem_len = file_name.len().checked_sub(JAR_SUFFIX.len())?;
            if stem_len == 0 {
                return None;
            }

            return Some(Self {
                display_name: file_name[..stem_len].to_string(),
                jar_name: file_name.to_string(),
                enabled: true,
            });
        }

        if let Some(jar_lower) = lower.strip_suffix(DISABLE_SUFFIX)
            && jar_lower.ends_with(JAR_SUFFIX)
        {
            let jar_len = file_name.len() - DISABLE_SUFFIX.len();
            let stem_len = jar_len - JAR_SUFFIX.len();
            if stem_len == 0 {
                return None;
            }

            return Some(Self {
                display_name: file_name[..stem_len].to_string(),
                jar_name: file_name[..jar_len].to_string(),
                enabled: false,
            });
        }

        None
    }

    fn disabled_name(&self) -> String {
        format!("{}{DISABLE_SUFFIX}", self.jar_name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModEntry {
    /// Actual file name on disk
    pub file_name: String,
    /// Name used for display
    pub display_name: String,
    /// Full path to the file
    pub path: PathBuf,
    /// Whether this mod is enabled (`true` = `*.jar`, `false` = `*.jar.disabled`)
    pub enabled: bool,
    /// Size of the file
    pub size: u64,
}

#[derive(Debug)]
pub struct BatchModResult {
    pub succeeded: Vec<String>,
    pub skipped: Vec<String>, // If already in the target state
    pub failed: Vec<(String, CoreError)>,
}

pub fn list_mods(path: &Path) -> Result<Vec<ModEntry>> {
    let mut entries = Vec::new();

    if !path.exists() {
        return Ok(entries);
    }

    for entry in fs::read_dir(path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })? {
        let Ok(entry) = entry else {
            continue;
        };

        let Ok(file_name) = entry.file_name().into_string() else {
            warn!(
                "Skipping mod entry with non-UTF-8 file name: {:?}",
                entry.path()
            );
            continue;
        };

        let Some(parsed) = ModName::parse(&file_name) else {
            continue;
        };

        let path = entry.path();

        if !path.is_file() {
            continue;
        }

        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };

        let size = metadata.len();

        entries.push(ModEntry {
            file_name,
            display_name: parsed.display_name,
            path,
            enabled: parsed.enabled,
            size,
        });
    }

    entries.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
            .then_with(|| a.file_name.cmp(&b.file_name))
    });

    Ok(entries)
}

pub fn set_mod_enabled(mods_dir: &Path, file_name: &str, enabled: bool) -> Result<ModEntry> {
    let Some(parsed) = ModName::parse(file_name) else {
        return Err(CoreError::InvalidFileName {
            name: file_name.to_string(),
        });
    };

    let dist = mods_dir.join(file_name);

    if !dist.exists() || !dist.is_file() {
        return Err(CoreError::ModNotFound {
            name: file_name.to_string(),
        });
    }

    // Return early if already in the target state.
    if parsed.enabled == enabled {
        let metadata = fs::metadata(&dist).map_err(|source| CoreError::Io {
            path: dist.clone(),
            source,
        })?;
        return Ok(ModEntry {
            file_name: file_name.to_string(),
            display_name: parsed.display_name,
            path: dist,
            enabled,
            size: metadata.len(),
        });
    }

    let target_name = if enabled {
        parsed.jar_name
    } else {
        parsed.disabled_name()
    };

    let target = mods_dir.join(&target_name);

    if target.exists() {
        return Err(CoreError::ModAlreadyExists { path: target });
    }

    fs::rename(&dist, &target).map_err(|source| CoreError::Io {
        path: target.clone(),
        source,
    })?;

    let metadata = fs::metadata(&target).map_err(|source| CoreError::Io {
        path: target.clone(),
        source,
    })?;

    Ok(ModEntry {
        file_name: target_name,
        display_name: parsed.display_name,
        path: target,
        enabled,
        size: metadata.len(),
    })
}

pub fn set_mods_enabled<S: AsRef<str>>(
    mods_dir: &Path,
    file_names: &[S],
    enabled: bool,
) -> BatchModResult {
    let mut result = BatchModResult {
        succeeded: Vec::new(),
        skipped: Vec::new(),
        failed: Vec::new(),
    };

    for file_name in file_names {
        let file_name = file_name.as_ref();

        let already_in_target =
            ModName::parse(file_name).is_some_and(|parsed| parsed.enabled == enabled);

        if already_in_target && is_safe_filename(file_name) && mods_dir.join(file_name).is_file() {
            result.skipped.push(file_name.to_string());
            continue;
        }

        match set_mod_enabled(mods_dir, file_name, enabled) {
            Ok(updated) => result.succeeded.push(updated.file_name),
            Err(err) => result.failed.push((file_name.to_string(), err)),
        }
    }

    result
}

pub fn delete_mod(mods_dir: &Path, file_name: &str) -> Result<()> {
    if ModName::parse(file_name).is_none() {
        return Err(CoreError::InvalidFileName {
            name: file_name.to_string(),
        });
    }

    let path = mods_dir.join(file_name);

    if !path.is_file() {
        return Err(CoreError::ModNotFound {
            name: file_name.to_string(),
        });
    }

    fs::remove_file(&path).map_err(|source| CoreError::Io { path, source })?;

    Ok(())
}

pub fn delete_mods<S: AsRef<str>>(mods_dir: &Path, file_names: &[S]) -> BatchModResult {
    let mut result = BatchModResult {
        succeeded: Vec::new(),
        skipped: Vec::new(),
        failed: Vec::new(),
    };

    for file_name in file_names {
        let file_name = file_name.as_ref();

        match delete_mod(mods_dir, file_name) {
            Ok(()) => result.succeeded.push(file_name.to_string()),
            Err(err) => result.failed.push((file_name.to_string(), err)),
        }
    }

    result
}

pub fn import_mod(mods_dir: &Path, source: &Path) -> Result<ModEntry> {
    if !source.is_file() {
        return Err(CoreError::ModNotFound {
            name: source.display().to_string(),
        });
    }

    let file_name =
        source
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| CoreError::InvalidFileName {
                name: source.display().to_string(),
            })?;

    let Some(parsed) = ModName::parse(file_name) else {
        return Err(CoreError::InvalidFileName {
            name: file_name.to_string(),
        });
    };

    fs::create_dir_all(mods_dir).map_err(|source| CoreError::Io {
        path: mods_dir.to_path_buf(),
        source,
    })?;

    let target = mods_dir.join(file_name);
    if target.exists() {
        return Err(CoreError::ModAlreadyExists { path: target });
    }

    let enabled_target = mods_dir.join(&parsed.jar_name);
    if enabled_target.exists() {
        return Err(CoreError::ModAlreadyExists {
            path: enabled_target,
        });
    }

    let disabled_target = mods_dir.join(parsed.disabled_name());
    if disabled_target.exists() {
        return Err(CoreError::ModAlreadyExists {
            path: disabled_target,
        });
    }

    let tmp_path = mods_dir.join(format!(".{file_name}.tmp.{}", std::process::id()));

    // Do not propagate errors directly with `?`, or leftover files will remain.
    let copy_res = fs::copy(source, &tmp_path).map_err(|source| CoreError::Io {
        path: tmp_path.clone(),
        source,
    });

    if let Err(err) = copy_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(CoreError::Io {
            path: target,
            source: err,
        });
    }

    let metadata = fs::metadata(&target).map_err(|source| CoreError::Io {
        path: target.clone(),
        source,
    })?;

    Ok(ModEntry {
        file_name: file_name.to_string(),
        display_name: parsed.display_name,
        path: target,
        enabled: parsed.enabled,
        size: metadata.len(),
    })
}

pub fn import_mods<P: AsRef<Path>>(mods_dir: &Path, sources: &[P]) -> BatchModResult {
    let mut result = BatchModResult {
        succeeded: Vec::new(),
        skipped: Vec::new(),
        failed: Vec::new(),
    };

    for source in sources {
        let source = source.as_ref();
        let label = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.display().to_string());

        // If the user picked a file already inside mods_dir, treat as skipped instead of error.
        if let Some(name) = source.file_name().and_then(|n| n.to_str())
            && ModName::parse(name).is_some()
            && let (Ok(src_canon), Ok(dst_canon)) = (
                fs::canonicalize(source),
                fs::canonicalize(mods_dir.join(name)),
            )
            && src_canon == dst_canon
        {
            result.skipped.push(label);
            continue;
        }

        match import_mod(mods_dir, source) {
            Ok(entry) => result.succeeded.push(entry.file_name),
            Err(err) => result.failed.push((label, err)),
        }
    }

    result
}
