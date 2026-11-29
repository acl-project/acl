// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod download;

use std::{
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::{
    error::{CoreError, Result},
    java::download::JavaProvider,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ManagedJavaVersion {
    Java8 = 8,
    Java17 = 17,
    Java21 = 21,
    Java25 = 25,
}

impl ManagedJavaVersion {
    pub const ALL: [Self; 4] = [Self::Java8, Self::Java17, Self::Java21, Self::Java25];

    pub const fn major(self) -> u32 {
        self as u32
    }

    /// Maps the Java major version required by the game metadata to the managed LTS version to be provided.
    pub const fn from_required_major(required: u32) -> Option<Self> {
        match required {
            0..=8 => Some(Self::Java8),
            9..=17 => Some(Self::Java17),
            18..=21 => Some(Self::Java21),
            22..=25 => Some(Self::Java25),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JavaSource {
    #[default]
    Discovered,
    Imported,
    Managed,
}

impl JavaSource {
    const fn priority(self) -> u8 {
        match self {
            Self::Discovered => 0,
            Self::Imported => 1,
            Self::Managed => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaInfo {
    /// Full version string (e.g., "17.0.10", "1.8.0_402", "21.0.2").
    pub version: String,
    /// Parsed major version (e.g., 8 for "1.8.x", 17 for "17.x", 21 for "21.x").
    pub major_version: u32,
    /// Optional vendor or runtime name (e.g., "OpenJDK", "Java(TM)").
    pub vendor: Option<String>,
    /// Whether this is a 64-bit JVM.
    pub is_64bit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaInstallation {
    /// Path to the `java` executable binary.
    pub path: PathBuf,
    pub info: JavaInfo,
    #[serde(default)]
    pub source: JavaSource,
}

impl JavaInfo {
    /// The input is `java -XshowSettings:properties - ￺version`
    pub fn parse_from_output(path: &Path, output: &str) -> Result<Self> {
        let mut java_version = None;
        let mut spec_version = None;
        let mut vendor = None;
        let mut bitness = None;

        for line in output.lines() {
            let trimmed = line.trim();
            if let Some((key, value)) = trimmed.split_once('=') {
                let k = key.trim();
                let v = value.trim();

                match k {
                    "java.version" => java_version = Some(v),
                    "java.specification.version" => spec_version = Some(v),
                    "java.vendor" => vendor = Some(v),
                    "sun.arch.data.model" => bitness = Some(v),
                    _ => {}
                }
            }
        }

        let version = java_version.ok_or_else(|| CoreError::JavaProbeFailed {
            path: path.to_path_buf(),
            reason: "Missing java.version property".into(),
        })?;
        let spec = spec_version.ok_or_else(|| CoreError::JavaProbeFailed {
            path: path.to_path_buf(),
            reason: "Missing java.specification.version property".into(),
        })?;

        let major_version = if let Some(stripped) = spec.strip_prefix("1.") {
            stripped.parse::<u32>()
        } else {
            spec.parse::<u32>()
        }
        .map_err(|_| CoreError::JavaProbeFailed {
            path: path.to_path_buf(),
            reason: format!("Failed to parse major version from '{spec}'"),
        })?;

        let is_64bit = bitness == Some("64");

        Ok(Self {
            version: version.to_string(),

            major_version,

            vendor: vendor.map(|s| s.to_string()),

            is_64bit,
        })
    }
}

pub fn probe_java(java_path: &Path) -> Result<JavaInstallation> {
    probe_java_with_source(java_path, JavaSource::Discovered)
}

pub fn probe_java_with_source(java_path: &Path, source: JavaSource) -> Result<JavaInstallation> {
    let output = Command::new(java_path)
        .args(["-XshowSettings:properties", "-version"])
        .output()
        .map_err(|e| CoreError::Io {
            path: java_path.to_path_buf(),
            source: e,
        })?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let info = JavaInfo::parse_from_output(java_path, &combined)?;

    debug!(
        "Probed Java runtime {} ({}) at {}",
        info.major_version,
        info.vendor.as_ref().map_or("Unknown", |v| v),
        java_path.display()
    );

    Ok(JavaInstallation {
        path: java_path.to_path_buf(),
        info,
        source,
    })
}

fn try_add(
    path: &Path,
    seen: &mut HashSet<PathBuf>,
    source: JavaSource,
) -> Option<JavaInstallation> {
    if !path.is_file() {
        return None;
    }

    let path = fs::canonicalize(path).ok()?;

    if !seen.insert(path.clone()) {
        return None;
    }

    probe_java_with_source(&path, source).ok()
}

fn java_from_dir(
    seen: &mut HashSet<PathBuf>,
    dir: &Path,
    source: JavaSource,
) -> Vec<JavaInstallation> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut javas = Vec::new();
    for entry in entries.flatten() {
        let java_path = entry.path().join("bin").join("java");
        if let Some(java) = try_add(&java_path, seen, source) {
            javas.push(java);
        }
    }
    javas
}

fn java_from_pattern(seen: &mut HashSet<PathBuf>) -> Vec<JavaInstallation> {
    let mut dirs = vec![
        PathBuf::from("/usr/lib/jvm"),
        PathBuf::from("/usr/java"),
        PathBuf::from("/usr/lib64/jvm"),
        PathBuf::from("/opt/java"),
        PathBuf::from("/opt/jdk"),
    ];

    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".jdks"));
        dirs.push(home.join(".sdkman/candidates/java"));
        dirs.push(home.join(".local/share/mise/installs/java"));
    }

    let mut javas = Vec::new();
    for dir in dirs {
        javas.extend(java_from_dir(seen, &dir, JavaSource::Discovered));
    }
    javas
}

fn java_from_home(seen: &mut HashSet<PathBuf>) -> Option<JavaInstallation> {
    let raw = env::var_os("JAVA_HOME")?;
    let home = PathBuf::from(raw);

    let java_path = home.join("bin").join("java");
    try_add(&java_path, seen, JavaSource::Discovered)
}

fn java_from_path(seen: &mut HashSet<PathBuf>) -> Vec<JavaInstallation> {
    let mut vec = Vec::new();

    if let Some(path) = env::var_os("PATH") {
        for p in env::split_paths(&path) {
            let path = p.join("java");

            if let Some(java) = try_add(&path, seen, JavaSource::Discovered) {
                vec.push(java);
            }
        }
    }

    vec
}

/// Search for Java by scanning common system directories and checking JAVA_HOME and PATH.
pub fn discover_java_installations(runtimes_dir: Option<&Path>) -> Vec<JavaInstallation> {
    let mut seen = HashSet::new();
    let mut javas = Vec::new();

    if let Some(runtimes_dir) = runtimes_dir {
        for provider in JavaProvider::ALL {
            let scan_dir = runtimes_dir.join(provider.as_str());
            javas.extend(java_from_dir(&mut seen, &scan_dir, JavaSource::Managed));
        }
    }

    javas.append(&mut java_from_pattern(&mut seen));

    if let Some(java) = java_from_home(&mut seen) {
        javas.push(java);
    }

    javas.append(&mut java_from_path(&mut seen));

    javas
}

/// Sort Java installations by major version (desc), full version (desc), then path (asc).
pub fn sort_java_installations(javas: &mut [JavaInstallation]) {
    javas.sort_by(|a, b| {
        b.info
            .major_version
            .cmp(&a.info.major_version)
            .then_with(|| b.info.version.cmp(&a.info.version))
            .then_with(|| a.path.cmp(&b.path))
    });
}

/// Merge newly discovered Java installations with existing entries, preserving
/// valid imported/managed runtimes and deduplicating by path.
pub fn merge_java_installations(
    existing: &[JavaInstallation],
    discovered: Vec<JavaInstallation>,
) -> Vec<JavaInstallation> {
    let mut seen: HashMap<PathBuf, JavaInstallation> = HashMap::new();

    // Insert freshly discovered entries first so their probed JavaInfo is preferred.
    for java in discovered {
        seen.entry(java.path.clone())
            .and_modify(|cur| {
                if java.source.priority() > cur.source.priority() {
                    cur.source = java.source;
                }
            })
            .or_insert(java);
    }

    // Preserve existing imported/managed entries that still exist on disk.
    for java in existing {
        if matches!(java.source, JavaSource::Imported | JavaSource::Managed) {
            // Simply check whether the Java binary exists here.
            if java.path.is_file() {
                seen.entry(java.path.clone())
                    .and_modify(|cur| {
                        if java.source.priority() > cur.source.priority() {
                            cur.source = java.source;
                        }
                    })
                    .or_insert_with(|| java.clone());
            }
        }
    }

    let mut result: Vec<JavaInstallation> = seen.into_values().collect();

    sort_java_installations(&mut result);

    result
}

/// Imports a Java installation manually.
pub fn import_java(input_path: &Path) -> Result<JavaInstallation> {
    let input_path = if input_path.is_dir() {
        input_path.join("bin").join("java")
    } else {
        input_path.to_path_buf()
    };

    let normal = fs::canonicalize(&input_path).map_err(|source| CoreError::Io {
        path: input_path,
        source,
    })?;

    probe_java_with_source(&normal, JavaSource::Imported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_modern_java_output() {
        let output = r#"
Property settings:
    java.specification.version = 21
    java.vendor = Eclipse Adoptium
    java.version = 21.0.2
    sun.arch.data.model = 64
"#;
        let path = Path::new("/mock/jvm/java-21/bin/java");
        let info = JavaInfo::parse_from_output(path, output).expect("should parse successfully");

        assert_eq!(info.version, "21.0.2");
        assert_eq!(info.major_version, 21);
        assert_eq!(info.vendor.as_deref(), Some("Eclipse Adoptium"));
        assert!(info.is_64bit);
    }

    #[test]
    fn test_parse_legacy_java8_output() {
        let output = r#"
Property settings:
    java.specification.version = 1.8
    java.vendor = Oracle Corporation
    java.version = 1.8.0_402
    sun.arch.data.model = 64
"#;
        let path = Path::new("/mock/jvm/java-8/bin/java");
        let info = JavaInfo::parse_from_output(path, output).expect("should parse legacy Java 8");

        assert_eq!(info.version, "1.8.0_402");
        assert_eq!(info.major_version, 8);
        assert_eq!(info.vendor.as_deref(), Some("Oracle Corporation"));
        assert!(info.is_64bit);
    }

    #[test]
    fn test_parse_32bit_and_missing_vendor() {
        let output = r#"
    java.specification.version = 17
    java.version = 17.0.1
    sun.arch.data.model = 32
"#;
        let path = Path::new("/mock/jvm/java-32bit/bin/java");
        let info = JavaInfo::parse_from_output(path, output).expect("should parse 32-bit java");

        assert_eq!(info.version, "17.0.1");
        assert_eq!(info.major_version, 17);
        assert_eq!(info.vendor, None);
        assert!(!info.is_64bit);
    }

    #[test]
    fn test_parse_missing_java_version_fails() {
        let output = r#"
    java.specification.version = 21
    sun.arch.data.model = 64
"#;
        let path = Path::new("/mock/jvm/invalid/bin/java");
        let err = JavaInfo::parse_from_output(path, output)
            .expect_err("should fail without java.version");
        match err {
            CoreError::JavaProbeFailed {
                path: err_path,
                reason,
            } => {
                assert_eq!(err_path, path);
                assert!(reason.contains("Missing java.version property"));
            }
            _ => panic!("Unexpected error variant: {err:?}"),
        }
    }

    #[test]
    fn test_parse_missing_spec_version_fails() {
        let output = r#"
    java.version = 21.0.2
    sun.arch.data.model = 64
"#;
        let path = Path::new("/mock/jvm/invalid/bin/java");
        let err = JavaInfo::parse_from_output(path, output)
            .expect_err("should fail without java.specification.version");
        match err {
            CoreError::JavaProbeFailed {
                path: err_path,
                reason,
            } => {
                assert_eq!(err_path, path);
                assert!(reason.contains("Missing java.specification.version property"));
            }
            _ => panic!("Unexpected error variant: {err:?}"),
        }
    }

    #[test]
    fn test_parse_invalid_major_version_fails() {
        let output = r#"
    java.version = 21.0.2
    java.specification.version = invalid_version
    sun.arch.data.model = 64
"#;
        let path = Path::new("/mock/jvm/invalid/bin/java");
        let err = JavaInfo::parse_from_output(path, output)
            .expect_err("should fail with non-numeric spec version");
        match err {
            CoreError::JavaProbeFailed {
                path: err_path,
                reason,
            } => {
                assert_eq!(err_path, path);
                assert!(reason.contains("Failed to parse major version"));
            }
            _ => panic!("Unexpected error variant: {err:?}"),
        }
    }
}
