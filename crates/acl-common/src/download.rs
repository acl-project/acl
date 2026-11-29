// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};
use sha2::Sha256;
use thiserror::Error;
use tokio::io::AsyncWriteExt;

pub trait ProgressReporter: Send + Sync {
    fn report(&self, done: u64, total: u64);
}

#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("HTTP request failed for '{url}': {source}")]
    Http {
        url: String,
        #[source]
        source: reqwest::Error,
    },

    #[error("I/O error at path '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Checksum mismatch for '{path}': expected {expected}, got {actual}")]
    ChecksumMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
}

pub type Result<T> = std::result::Result<T, DownloadError>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    Sha1(String),
    Sha256(String),
}

fn part_path(dest: &Path) -> PathBuf {
    let mut path = dest.as_os_str().to_os_string();
    path.push(".part");
    PathBuf::from(path)
}

/// Downloads a single or large file. Avoid using this for batch-downloading many small files.
pub async fn download_file(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected_size: Option<u64>,
    checksum: Option<Checksum>,
    reporter: Option<&dyn ProgressReporter>,
) -> Result<()> {
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|source| DownloadError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
    }

    let tmp = part_path(dest);

    if let Err(err) = download_to_part(client, url, &tmp, expected_size, checksum, reporter).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err);
    }

    tokio::fs::rename(&tmp, dest)
        .await
        .map_err(|source| DownloadError::Io {
            path: dest.to_path_buf(),
            source,
        })?;

    Ok(())
}

async fn download_to_part(
    client: &reqwest::Client,
    url: &str,
    tmp: &Path,
    expected_size: Option<u64>,
    checksum: Option<Checksum>,
    reporter: Option<&dyn ProgressReporter>,
) -> Result<()> {
    let mut resp = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|source| DownloadError::Http {
            url: url.to_string(),
            source,
        })?;

    let total = resp.content_length().or(expected_size).unwrap_or(0);
    let mut downloaded: u64 = 0;

    let mut file = tokio::fs::File::create(tmp)
        .await
        .map_err(|source| DownloadError::Io {
            path: tmp.to_path_buf(),
            source,
        })?;

    let mut sha1_hasher = matches!(checksum, Some(Checksum::Sha1(_))).then(Sha1::new);
    let mut sha256_hasher = matches!(checksum, Some(Checksum::Sha256(_))).then(Sha256::new);

    if let Some(r) = reporter {
        r.report(0, total);
    }

    while let Some(chunk) = resp.chunk().await.map_err(|source| DownloadError::Http {
        url: url.to_string(),
        source,
    })? {
        file.write_all(&chunk)
            .await
            .map_err(|source| DownloadError::Io {
                path: tmp.to_path_buf(),
                source,
            })?;

        if let Some(h) = &mut sha1_hasher {
            h.update(&chunk);
        }
        if let Some(h) = &mut sha256_hasher {
            h.update(&chunk);
        }

        downloaded = downloaded.saturating_add(chunk.len() as u64);
        if let Some(r) = reporter {
            r.report(downloaded, total.max(downloaded));
        }
    }

    // Ensure all pending async writes in Tokio's blocking pool finish before renaming.
    file.flush().await.map_err(|source| DownloadError::Io {
        path: tmp.to_path_buf(),
        source,
    })?;

    match checksum {
        Some(Checksum::Sha1(expected)) => {
            if let Some(h) = sha1_hasher {
                let actual = hex::encode(h.finalize());
                if !actual.eq_ignore_ascii_case(expected.trim()) {
                    return Err(DownloadError::ChecksumMismatch {
                        path: tmp.to_path_buf(),
                        expected,
                        actual,
                    });
                }
            }
        }
        Some(Checksum::Sha256(expected)) => {
            if let Some(h) = sha256_hasher {
                let actual = hex::encode(h.finalize());
                if !actual.eq_ignore_ascii_case(expected.trim()) {
                    return Err(DownloadError::ChecksumMismatch {
                        path: tmp.to_path_buf(),
                        expected,
                        actual,
                    });
                }
            }
        }
        None => {}
    }

    Ok(())
}
