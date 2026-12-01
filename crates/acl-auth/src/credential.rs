// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use oo7::Keyring;
use uuid::Uuid;

use crate::microsoft::types::MicrosoftTokenBundle;
use crate::{AuthError, Result};
const SERVICE_NAME: &str = "adwaita-craft-launcher";

pub struct CredentialStore;

impl CredentialStore {
    fn attrs(uuid: Uuid) -> [(&'static str, String); 2] {
        [
            ("service", SERVICE_NAME.to_string()),
            ("username", uuid.to_string()),
        ]
    }

    /// Save the token. If the system keyring fails, throw an error directly and never proceed with any subsequent persistence.
    pub async fn set(uuid: Uuid, tokens: &MicrosoftTokenBundle) -> Result<()> {
        let keyring = Keyring::new().await?;
        let attrs = Self::attrs(uuid);
        // Store as a String rather than raw bytes (`u8`). Since `u8` isn't encrypted anyway,
        // unauthorized access implies a system-level compromise rather than a launcher flaw.
        // Using a String also makes the JSON human-readable in tools like Seahorse instead of a binary blob.
        let payload = serde_json::to_string(tokens)?;
        let label = format!("Adwaita Craft Launcher ({uuid})");
        keyring
            .create_item(&label, &attrs, oo7::Secret::text(payload), true)
            .await?;

        Ok(())
    }
    /// Get the token.
    pub async fn get(uuid: Uuid) -> Result<MicrosoftTokenBundle> {
        let keyring = Keyring::new().await?;
        let attrs = Self::attrs(uuid);
        let items = keyring.search_items(&attrs).await?;
        let item = items
            .into_iter()
            .next()
            .ok_or(AuthError::CredentialNotFound)?;
        let secret = item.secret().await?;
        Ok(serde_json::from_slice(secret.as_bytes())?)
    }

    pub async fn delete(uuid: Uuid) -> Result<()> {
        let keyring = Keyring::new().await?;
        let attrs = Self::attrs(uuid);
        keyring.delete(&attrs).await?;
        Ok(())
    }
}
