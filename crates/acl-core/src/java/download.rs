// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::path::{Path, PathBuf};

use acl_common::arch::Arch;
use acl_common::fs::{TempDirGuard, is_safe_link_target, is_safe_relative_path};
use acl_common::platform::Libc;
use flate2::read::GzDecoder;
use serde::Deserialize;
use tar::{Archive, EntryType};

use crate::java::ManagedJavaVersion;

use crate::{CoreError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JavaProvider {
    Temurin,
    Zulu,
    // We don't want to support the Microsoft JDK used by Mojang because their API is terrible.
}

impl JavaProvider {
    pub const ALL: [Self; 2] = [Self::Temurin, Self::Zulu];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Temurin => "temurin",
            Self::Zulu => "zulu",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Temurin => "Temurin",
            Self::Zulu => "Zulu",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaPackage {
    pub provider: JavaProvider,
    pub version: String, // eg "21.0.5+11" / "21.0.5"
    pub url: String,
    pub sha256: Option<String>,
    pub size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TemurinVersion {
    semver: String,
}

#[derive(Debug, Deserialize)]
struct TemurinPackage {
    link: String,
    #[serde(default)]
    checksum: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct TemurinBinary {
    package: TemurinPackage,
}

#[derive(Debug, Deserialize)]
struct TemurinAsset {
    release_name: String,
    #[serde(default)]
    version: Option<TemurinVersion>,
    binary: TemurinBinary,
}

impl From<TemurinAsset> for JavaPackage {
    fn from(asset: TemurinAsset) -> Self {
        let version = asset
            .version
            .map(|v| v.semver)
            .filter(|s| !s.is_empty())
            .unwrap_or(asset.release_name);

        Self {
            provider: JavaProvider::Temurin,
            version,
            url: asset.binary.package.link,
            sha256: asset.binary.package.checksum,
            size: asset.binary.package.size,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ZuluPackage {
    package_uuid: String,
    name: String,
    #[serde(default)]
    java_version: Vec<u32>,
    download_url: String,
    #[serde(default)]
    sha256_hash: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct ZuluPackageDetail {
    #[serde(default)]
    sha256_hash: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

impl From<ZuluPackage> for JavaPackage {
    fn from(pkg: ZuluPackage) -> Self {
        let version = if pkg.java_version.is_empty() {
            pkg.name
        } else {
            pkg.java_version
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(".")
        };

        Self {
            provider: JavaProvider::Zulu,
            version,
            url: pkg.download_url,
            sha256: pkg.sha256_hash,
            size: pkg.size,
        }
    }
}

async fn fetch_temurin(
    client: &reqwest::Client,
    version: ManagedJavaVersion,
) -> Result<JavaPackage> {
    let arch = Arch::current().ok_or(CoreError::UnsupportedArchitecture {
        arch: std::env::consts::ARCH.to_string(),
    })?;

    let arch_str = match arch {
        Arch::X64 => "x64",
        Arch::Aarch64 => "aarch64",
    };

    let libc = Libc::current();

    let os = match libc {
        Libc::Glibc => "linux",
        Libc::Musl => "alpine-linux",
    };

    let url = format!(
        "https://api.adoptium.net/v3/assets/latest/{}/hotspot",
        version.major()
    );

    for image_type in ["jre", "jdk"] {
        let resp = client
            .get(&url)
            .query(&[
                ("architecture", arch_str),
                ("image_type", image_type),
                ("os", os),
                ("vendor", "eclipse"),
            ])
            .send()
            .await
            .map_err(|e| CoreError::JavaDownloadFailed {
                reason: format!("Temurin request failed: {e}"),
            })?
            .error_for_status()
            .map_err(|e| CoreError::JavaDownloadFailed {
                reason: format!("Temurin HTTP error: {e}"),
            })?;

        let assets: Vec<TemurinAsset> =
            resp.json()
                .await
                .map_err(|e| CoreError::JavaDownloadFailed {
                    reason: format!("Failed to parse Temurin response: {e}"),
                })?;

        if let Some(asset) = assets.into_iter().next() {
            return Ok(asset.into());
        }
    }

    Err(CoreError::JavaDownloadFailed {
        reason: format!("No Temurin package found for Java {}", version.major()),
    })
}

async fn fetch_zulu(client: &reqwest::Client, version: ManagedJavaVersion) -> Result<JavaPackage> {
    let arch = Arch::current().ok_or(CoreError::UnsupportedArchitecture {
        arch: std::env::consts::ARCH.to_string(),
    })?;

    let arch_str = match arch {
        Arch::X64 => "x64",
        Arch::Aarch64 => "aarch64",
    };

    let libc = Libc::current();

    let os = match libc {
        Libc::Glibc => "linux_glibc",
        Libc::Musl => "linux_musl",
    };
    let major = version.major().to_string();

    for package_type in ["jre", "jdk"] {
        let resp = client
            .get("https://api.azul.com/metadata/v1/zulu/packages/")
            .query(&[
                ("java_version", major.as_str()),
                ("os", os),
                ("arch", arch_str),
                ("archive_type", "tar.gz"),
                ("java_package_type", package_type),
                ("javafx_bundled", "false"),
                ("latest", "true"),
                ("release_status", "ga"),
                ("availability_types", "CA"),
                ("crac_supported", "false"), // CRaC is not required, as Minecraft does not use this feature.
            ])
            .send()
            .await
            .map_err(|e| CoreError::JavaDownloadFailed {
                reason: format!("Zulu request failed: {e}"),
            })?
            .error_for_status()
            .map_err(|e| CoreError::JavaDownloadFailed {
                reason: format!("Zulu HTTP error: {e}"),
            })?;

        let packages: Vec<ZuluPackage> =
            resp.json()
                .await
                .map_err(|e| CoreError::JavaDownloadFailed {
                    reason: format!("Failed to parse Zulu response: {e}"),
                })?;

        if let Some(mut pkg) = packages.into_iter().next() {
            // Fetch package detail if list response omitted sha256_hash.
            if pkg.sha256_hash.is_none() {
                let detail_url = format!(
                    "https://api.azul.com/metadata/v1/zulu/packages/{}",
                    pkg.package_uuid
                );

                if let Ok(detail_resp) = client.get(&detail_url).send().await
                    && let Ok(detail_resp) = detail_resp.error_for_status()
                    && let Ok(detail) = detail_resp.json::<ZuluPackageDetail>().await
                {
                    pkg.sha256_hash = detail.sha256_hash;
                    if pkg.size.is_none() {
                        pkg.size = detail.size;
                    }
                }
            }

            return Ok(pkg.into());
        }
    }

    Err(CoreError::JavaDownloadFailed {
        reason: format!("No Zulu package found for Java {}", version.major()),
    })
}

pub async fn fetch_package(
    client: &reqwest::Client,
    version: ManagedJavaVersion,
    provider: JavaProvider,
) -> Result<JavaPackage> {
    match provider {
        JavaProvider::Temurin => fetch_temurin(client, version).await,
        JavaProvider::Zulu => fetch_zulu(client, version).await,
    }
}

pub fn extract_java(archive_path: &Path, target_dir: &Path) -> Result<PathBuf> {
    let parent = target_dir
        .parent()
        .ok_or_else(|| CoreError::JavaExtractFailed {
            reason: format!(
                "Target directory '{}' has no parent directory",
                target_dir.display()
            ),
        })?;

    let guard = TempDirGuard::create_in(parent, "extract").map_err(|source| CoreError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    let file = fs::File::open(archive_path).map_err(|source| CoreError::Io {
        path: archive_path.to_path_buf(),
        source,
    })?;
    let mut archive = Archive::new(GzDecoder::new(file));
    archive.set_preserve_permissions(true);

    let entries = archive
        .entries()
        .map_err(|e| CoreError::JavaExtractFailed {
            reason: format!("Failed to read tar entries: {e}"),
        })?;

    for entry in entries {
        let mut entry = entry.map_err(|e| CoreError::JavaExtractFailed {
            reason: format!("Failed to read tar entry: {e}"),
        })?;

        let entry_path = entry
            .path()
            .map_err(|e| CoreError::JavaExtractFailed {
                reason: format!("Invalid tar entry path: {e}"),
            })?
            .into_owned();

        let entry_type = entry.header().entry_type();
        if entry_type == EntryType::Directory && entry_path == Path::new(".") {
            continue;
        }

        if !is_safe_relative_path(&entry_path) {
            return Err(CoreError::JavaExtractFailed {
                reason: format!("Unsafe archive entry path: '{}'", entry_path.display()),
            });
        }

        if matches!(entry_type, EntryType::Symlink | EntryType::Link) {
            let link_target = entry
                .link_name()
                .map_err(|e| CoreError::JavaExtractFailed {
                    reason: format!("Invalid link target in archive: {e}"),
                })?
                .ok_or_else(|| CoreError::JavaExtractFailed {
                    reason: format!("Missing link target for '{}'", entry_path.display()),
                })?;

            let is_hard_link = entry_type == EntryType::Link;
            if !is_safe_link_target(&entry_path, &link_target, is_hard_link) {
                return Err(CoreError::JavaExtractFailed {
                    reason: format!(
                        "Unsafe archive link '{}' -> '{}'",
                        entry_path.display(),
                        link_target.display()
                    ),
                });
            }
        }

        entry
            .unpack_in(guard.path())
            .map_err(|e| CoreError::JavaExtractFailed {
                reason: format!("Failed to unpack '{}': {e}", entry_path.display()),
            })?;
    }

    // Unwrap a single top-level directory (e.g. `jdk-21.0.5+11-jre/`).
    let mut top_entries: Vec<PathBuf> = fs::read_dir(guard.path())
        .map_err(|source| CoreError::Io {
            path: guard.path().to_path_buf(),
            source,
        })?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();

    let src_dir = if top_entries.len() == 1 && top_entries[0].is_dir() {
        top_entries.swap_remove(0)
    } else {
        guard.path().to_path_buf()
    };

    // Verify the Java binary after extraction.
    let java_bin = src_dir.join("bin").join("java");
    if !java_bin.is_file() {
        return Err(CoreError::JavaExtractFailed {
            reason: format!("Extracted runtime is missing '{}'", java_bin.display()),
        });
    }

    if target_dir.exists() {
        fs::remove_dir_all(target_dir).map_err(|source| CoreError::Io {
            path: target_dir.to_path_buf(),
            source,
        })?;
    }

    fs::rename(&src_dir, target_dir).map_err(|source| CoreError::Io {
        path: target_dir.to_path_buf(),
        source,
    })?;

    // Re-verify that the Java binary exists after moving.
    let java_bin = target_dir.join("bin").join("java");
    if !java_bin.is_file() {
        return Err(CoreError::JavaExtractFailed {
            reason: format!("Extracted runtime is missing '{}'", java_bin.display()),
        });
    }

    Ok(java_bin)
}
