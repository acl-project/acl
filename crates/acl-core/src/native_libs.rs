// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use std::{
    collections::{BTreeMap, HashSet},
    env,
    ffi::OsStr,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

use acl_common::arch::Arch;
use acl_minecraft::VersionMetadata;
use tracing::{debug, info, warn};

const ELF_MAGIC: [u8; 4] = *b"\x7fELF";
const ELFCLASS32: u8 = 1;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ET_DYN: u16 = 3;
const EM_386: u16 = 3;
const EM_ARM: u16 = 40;
const EM_X86_64: u16 = 62;
const EM_AARCH64: u16 = 183;

/// Directly inspect the 20-byte ELF header to determine if it is compatible.
fn is_compatible_elf_so(path: &Path, arch: Option<Arch>, is_64bit: bool) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };

    let mut header = [0u8; 20];
    if file.read_exact(&mut header).is_err() {
        return false;
    }

    // First 4-byte magic number \x7fELF
    if header[0..4] != ELF_MAGIC {
        return false;
    }

    // Byte 5 (EI_CLASS): 0x02 = 64-bit, 0x01 = 32-bit
    let expected_class = if is_64bit { ELFCLASS64 } else { ELFCLASS32 };
    if header[4] != expected_class {
        return false;
    }

    // Byte 6 (EI_DATA): x86_64 & aarch64 = little-endian (0x01)
    if header[5] != ELFDATA2LSB {
        return false;
    }

    // Must be a shared object (ET_DYN) and match the target architecture
    let e_type = u16::from_le_bytes([header[16], header[17]]);
    if e_type != ET_DYN {
        return false;
    }

    let e_machine = u16::from_le_bytes([header[18], header[19]]);
    match (arch, is_64bit) {
        (Some(Arch::X64), true) => e_machine == EM_X86_64,
        (Some(Arch::X64), false) => e_machine == EM_386,
        (Some(Arch::Aarch64), true) => e_machine == EM_AARCH64,
        (Some(Arch::Aarch64), false) => e_machine == EM_ARM,

        (None, _) => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NativeLibKind {
    Glfw,
    OpenAl,
    FreeType,
    Jemalloc,
    Sdl3,
}

impl NativeLibKind {
    pub const ALL: &[Self] = &[
        Self::Glfw,
        Self::OpenAl,
        Self::FreeType,
        Self::Jemalloc,
        Self::Sdl3,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Glfw => "GLFW",
            Self::OpenAl => "OpenAL",
            Self::FreeType => "FreeType",
            Self::Jemalloc => "jemalloc",
            Self::Sdl3 => "SDL3",
        }
    }

    pub const fn jvm_property(self) -> &'static str {
        match self {
            Self::Glfw => "org.lwjgl.glfw.libname",
            Self::OpenAl => "org.lwjgl.openal.libname",
            Self::FreeType => "org.lwjgl.freetype.libname",
            Self::Jemalloc => "org.lwjgl.system.jemalloc.libname",
            Self::Sdl3 => "org.lwjgl.sdl.libname",
        }
    }

    pub const fn candidates(self) -> &'static [&'static str] {
        match self {
            Self::Glfw => &["libglfw.so.3", "libglfw.so"],
            Self::OpenAl => &["libopenal.so.1", "libopenal.so"],
            Self::FreeType => &["libfreetype.so.6", "libfreetype.so"],
            Self::Jemalloc => &["libjemalloc.so.2", "libjemalloc.so"],
            Self::Sdl3 => &["libSDL3.so.0", "libSDL3.so"],
        }
    }
    pub const fn maven_prefix(self) -> &'static str {
        match self {
            Self::Glfw => "org.lwjgl:lwjgl-glfw:",
            Self::OpenAl => "org.lwjgl:lwjgl-openal:",
            Self::FreeType => "org.lwjgl:lwjgl-freetype:",
            Self::Jemalloc => "org.lwjgl:lwjgl-jemalloc:",
            Self::Sdl3 => "org.lwjgl:lwjgl-sdl:",
        }
    }
}

/// Maintain the list manually, bypass the dynamic linker, and steer clear of dlopen (unlike PrismLauncher ;)
pub fn build_search_dirs(
    ld_library_path: Option<&OsStr>,
    arch: Option<Arch>,
    is_64bit: bool,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();

    let mut push_unique = |path: PathBuf| {
        if !path.as_os_str().is_empty() && seen.insert(path.clone()) {
            dirs.push(path);
        }
    };

    // LD_LIBRARY_PATH (compatible with user-defined, NixOS, container, and other environments)
    if let Some(raw) = ld_library_path {
        for path in env::split_paths(raw) {
            push_unique(path);
        }
    }

    // multiarch (Debian / Ubuntu)
    let multiarch_dirs: &[&str] = match (arch, is_64bit) {
        (Some(Arch::X64), true) => &["/usr/lib/x86_64-linux-gnu", "/lib/x86_64-linux-gnu"],
        (Some(Arch::X64), false) => &["/usr/lib/i386-linux-gnu", "/lib/i386-linux-gnu"],
        (Some(Arch::Aarch64), true) => &["/usr/lib/aarch64-linux-gnu", "/lib/aarch64-linux-gnu"],
        (Some(Arch::Aarch64), false) => {
            &["/usr/lib/arm-linux-gnueabihf", "/lib/arm-linux-gnueabihf"]
        }
        (None, _) => &[],
    };

    for dir in multiarch_dirs {
        push_unique(PathBuf::from(dir));
    }

    // Fedora / openSUSE / Arch / Alpine / Void / Gentoo etc.
    let standard_dirs: &[&str] = if is_64bit {
        &[
            "/usr/lib64",
            "/lib64",
            "/usr/lib",
            "/lib",
            "/usr/local/lib64",
            "/usr/local/lib",
        ]
    } else {
        &[
            "/usr/lib32",
            "/lib32",
            "/usr/lib",
            "/lib",
            "/usr/local/lib32",
            "/usr/local/lib",
        ]
    };

    for dir in standard_dirs {
        push_unique(PathBuf::from(dir));
    }

    dirs
}

pub fn library_search_dirs(is_64bit: bool) -> Vec<PathBuf> {
    build_search_dirs(
        std::env::var_os("LD_LIBRARY_PATH").as_deref(),
        Arch::current(),
        is_64bit,
    )
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemNativeLibs {
    libs: BTreeMap<NativeLibKind, PathBuf>,
}

fn find_in_dirs(
    kind: NativeLibKind,
    dirs: &[PathBuf],
    arch: Option<Arch>,
    is_64bit: bool,
) -> Option<PathBuf> {
    dirs.iter()
        .flat_map(|dir| kind.candidates().iter().map(move |name| dir.join(name)))
        .find(|path| path.is_file() && is_compatible_elf_so(path, arch, is_64bit))
}

impl SystemNativeLibs {
    pub fn detect_in_dirs(dirs: &[PathBuf], arch: Option<Arch>, is_64bit: bool) -> Self {
        let mut libs = BTreeMap::new();

        for lib in NativeLibKind::ALL {
            if let Some(path) = find_in_dirs(*lib, dirs, arch, is_64bit) {
                info!(
                    "Detected system {} library at {}",
                    lib.name(),
                    path.display()
                );
                libs.insert(*lib, path);
            } else {
                debug!(
                    "System {} library not found; falling back to bundled library",
                    lib.name()
                );
            }
        }

        Self { libs }
    }

    pub fn detect(is_64bit: bool) -> Self {
        let dirs = library_search_dirs(is_64bit);

        Self::detect_in_dirs(&dirs, Arch::current(), is_64bit)
    }

    pub fn get(&self, kind: NativeLibKind) -> Option<&PathBuf> {
        self.libs.get(&kind)
    }

    /// Apply JVM arguments, override LWJGL 3 native libraries, and skip already overridden arguments.
    pub fn apply_jvm_args(&self, metadata: &VersionMetadata, jvm_args: &mut Vec<String>) {
        let active_libs = metadata.active_libraries();

        for (&kind, path) in &self.libs {
            if !active_libs
                .iter()
                .any(|lib| lib.name.starts_with(kind.maven_prefix()))
            {
                continue;
            }

            let prefix = format!("-D{}=", kind.jvm_property());

            if jvm_args.iter().any(|arg| arg.starts_with(&prefix)) {
                debug!(
                    "Skipping system {} override because '{}' is already set",
                    kind.name(),
                    kind.jvm_property()
                );
                continue;
            }

            jvm_args.push(format!("{prefix}{}", path.display()));
        }
    }

    /// Replace legacy LWJGL 2 libraries with system libraries (applies to older versions only).
    pub fn apply_lwjgl2_overrides(&self, natives_dir: &Path, is_64bit: bool) {
        // Legacy versions always include liblwjgl64.so
        if !natives_dir.join("liblwjgl64.so").exists() {
            return;
        }

        let Some(system_openal) = self.get(NativeLibKind::OpenAl) else {
            return;
        };

        let target_name = if is_64bit {
            "libopenal64.so"
        } else {
            "libopenal.so"
        };

        let target = natives_dir.join(target_name);

        // Not extracted (e.g. modern LWJGL 3 on 64-bit), nothing to replace.
        if fs::symlink_metadata(&target).is_err() {
            return;
        }

        // Avoid deleting the original library if creating the symlink fails
        let tmp_link = natives_dir.join(format!(".{target_name}.tmp"));
        let _ = fs::remove_file(&tmp_link);

        if let Err(err) = std::os::unix::fs::symlink(system_openal, &tmp_link) {
            warn!(
                "Failed to create temporary symlink for '{}': {err}",
                target.display()
            );
            return;
        }

        if let Err(err) = fs::rename(&tmp_link, &target) {
            let _ = fs::remove_file(&tmp_link);
            warn!(
                "Failed to replace '{}' with system OpenAL '{}': {err}",
                target.display(),
                system_openal.display()
            );
            return;
        }

        info!(
            "Replaced '{}' with system OpenAL at {}",
            target.display(),
            system_openal.display()
        );
    }
}
