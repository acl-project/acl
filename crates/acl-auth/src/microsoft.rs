// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod client;
pub mod pkce;
pub mod session;
pub mod types;

pub use types::{MicrosoftLoginResult, MicrosoftRefreshResult};

const CLIENT_ID: Option<&'static str> = option_env!("CLIENT_ID");

use crate::{
    Account, AuthError, Result,
    microsoft::{
        client::{
            exchange_msa_for_xbox_token, exchange_xbox_token_for_xsts_token,
            exchange_xsts_for_minecraft_token, fetch_minecraft_profile, refresh_ms_token,
        },
        session::MicrosoftLoginSession,
        types::*,
    },
};

/// Client ID obtained from environment variables, used for Microsoft login
/// It is unavailable if the Microsoft login method is not available.
pub fn microsoft_client_id() -> Option<String> {
    std::env::var("CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|k| !k.is_empty())
        .or_else(|| {
            CLIENT_ID
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(str::to_string)
        })
}

pub struct MicrosoftAuth;

impl MicrosoftAuth {
    /// Perform the login operation; the caller must first create a session and open the browser.
    pub async fn login(
        session: MicrosoftLoginSession,
        client: &reqwest::Client,
    ) -> Result<MicrosoftLoginResult> {
        // What a terrible company!
        // It’s comparable to the Journey to the West.

        let code = session.wait_for_callback().await?;

        let ms_token = session
            .exchange_code_for_ms_token(client, MICROSOFT_OAUTH_TOKEN_URL, &code)
            .await?;

        let xbox_token =
            exchange_msa_for_xbox_token(client, XBOXLIVE_AUTHORIZE_URL, &ms_token.access_token)
                .await?;

        let xsts_token =
            exchange_xbox_token_for_xsts_token(client, XSTS_AUTHORIZE_URL, &xbox_token.token)
                .await?;

        let uhs = xsts_token
            .display_claims
            .xui
            .into_iter()
            .next()
            .map(|x| x.uhs)
            .ok_or_else(|| AuthError::TokenRequestFailed {
                status: 200,
                message: "Missing 'uhs' in Xbox Live response".into(),
            })?;

        let minecraft_token =
            exchange_xsts_for_minecraft_token(client, MINECRAFT_LOGIN_URL, &uhs, &xsts_token.token)
                .await?;

        let profile =
            fetch_minecraft_profile(client, MINECRAFT_PROFILE_URL, &minecraft_token.access_token)
                .await?;

        let skin_url = profile.active_skin_url();

        let account = Account::new_microsoft(profile.name, profile.id, skin_url)?;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let expires_at = now.saturating_add(minecraft_token.expires_in as i64);

        let tokens = MicrosoftTokenBundle {
            refresh_token: ms_token.refresh_token.unwrap_or_default(),
            access_token: minecraft_token.access_token,
            expires_at,
        };

        Ok(MicrosoftLoginResult { account, tokens })
    }

    pub async fn refresh(
        client: &reqwest::Client,
        client_id: &str,
        old_refresh_token: &str,
    ) -> Result<MicrosoftRefreshResult> {
        let ms_token = refresh_ms_token(
            client,
            MICROSOFT_OAUTH_TOKEN_URL,
            client_id,
            old_refresh_token,
        )
        .await?;

        let new_refresh_token = ms_token
            .refresh_token
            .unwrap_or_else(|| old_refresh_token.to_string());

        let xbox_token =
            exchange_msa_for_xbox_token(client, XBOXLIVE_AUTHORIZE_URL, &ms_token.access_token)
                .await?;

        let xsts_token =
            exchange_xbox_token_for_xsts_token(client, XSTS_AUTHORIZE_URL, &xbox_token.token)
                .await?;

        let uhs = xsts_token
            .display_claims
            .xui
            .into_iter()
            .next()
            .map(|x| x.uhs)
            .ok_or_else(|| AuthError::TokenRequestFailed {
                status: 200,
                message: "Missing 'uhs' in Xbox Live response".into(),
            })?;

        let minecraft_token =
            exchange_xsts_for_minecraft_token(client, MINECRAFT_LOGIN_URL, &uhs, &xsts_token.token)
                .await?;

        let profile =
            fetch_minecraft_profile(client, MINECRAFT_PROFILE_URL, &minecraft_token.access_token)
                .await?;

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let expires_at = now.saturating_add(minecraft_token.expires_in as i64);

        let tokens = MicrosoftTokenBundle {
            refresh_token: new_refresh_token,
            access_token: minecraft_token.access_token,
            expires_at,
        };

        let skin_url = profile.active_skin_url();
        Ok(MicrosoftRefreshResult {
            tokens,
            username: profile.name,
            uuid: profile.id,
            skin_url,
        })
    }
}
