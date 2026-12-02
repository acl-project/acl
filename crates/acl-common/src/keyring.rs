// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use oo7::Keyring;
use thiserror::Error;

pub const SERVICE_NAME: &str = "adwaita-craft-launcher";

#[derive(Debug, Error)]
pub enum KeyringError {
    #[error("Keyring error: {0}")]
    Keyring(#[from] oo7::Error),
}

pub async fn set_secret(
    label: &str,
    attr_key: &str,
    attr_val: &str,
    secret: &str,
) -> Result<(), KeyringError> {
    let keyring = Keyring::new().await?;
    let attrs = [("service", SERVICE_NAME), (attr_key, attr_val)];

    keyring
        .create_item(label, &attrs, oo7::Secret::text(secret), true)
        .await?;

    Ok(())
}

pub async fn get_secret(attr_key: &str, attr_val: &str) -> Result<Option<Vec<u8>>, KeyringError> {
    let keyring = Keyring::new().await?;
    let attrs = [("service", SERVICE_NAME), (attr_key, attr_val)];
    let items = keyring.search_items(&attrs).await?;
    let Some(item) = items.into_iter().next() else {
        return Ok(None);
    };

    let secret = item.secret().await?;
    Ok(Some(secret.as_bytes().to_vec()))
}

pub async fn delete_secret(attr_key: &str, attr_val: &str) -> Result<(), KeyringError> {
    let keyring = Keyring::new().await?;
    let attrs = [("service", SERVICE_NAME), (attr_key, attr_val)];
    keyring.delete(&attrs).await?;
    Ok(())
}
