// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LwjglMajor {
    V2,
    V3,
}

/// Detect LWJGL major generation from a single Maven coordinate.
pub fn lwjgl_major_from_coord(coord: &str) -> Option<LwjglMajor> {
    let coord = coord.split_once('@').map_or(coord, |(p, _)| p);
    let mut parts = coord.split(':');
    let (group, artifact) = (parts.next()?, parts.next()?);

    if artifact != "lwjgl" {
        return None;
    }

    match group {
        "org.lwjgl.lwjgl" => Some(LwjglMajor::V2),
        "org.lwjgl" => Some(LwjglMajor::V3),
        _ => None,
    }
}

/// Detect the highest LWJGL major generation from any iterator of Maven coordinates.
pub fn detect_lwjgl_major<I, S>(coords: I) -> Option<LwjglMajor>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    coords
        .into_iter()
        .filter_map(|c| lwjgl_major_from_coord(c.as_ref()))
        .max()
}
