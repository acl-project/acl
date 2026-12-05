// SPDX-FileCopyrightText: 2026 The Craft Port Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Libc {
    Glibc,
    Musl,
}

impl Libc {
    /// Returns the libc environment of the current target.
    pub const fn current() -> Self {
        if cfg!(target_env = "musl") {
            Self::Musl
        } else {
            Self::Glibc
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Glibc => "glibc",
            Self::Musl => "musl",
        }
    }

    pub fn is_musl(self) -> bool {
        matches!(self, Libc::Musl)
    }
}

pub fn is_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}
