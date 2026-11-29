// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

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
}
