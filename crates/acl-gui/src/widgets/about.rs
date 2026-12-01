// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use acl_common::platform::is_flatpak;
use acl_core::{LauncherDirs, system::memory_info};
use adw::prelude::*;
use relm4::adw;

use crate::{APP_ID, t};

pub fn show_about_dialog(parent: &impl IsA<gtk::Widget>, dirs: &LauncherDirs) {
    let dialog = adw::AboutDialog::builder()
        .application_name("Adwaita Craft Launcher")
        .application_icon(APP_ID)
        .developer_name("The Adwaita Craft Launcher Authors")
        .version(env!("CARGO_PKG_VERSION"))
        .comments(t!(
            "about-comments",
            "A native GNOME-style Minecraft launcher built with GTK4, libadwaita, and Relm4."
        ))
        .website("https://github.com/acl-project/acl")
        .issue_url("https://github.com/acl-project/acl/issues")
        .copyright("© 2026 The Adwaita Craft Launcher Authors")
        .license_type(gtk::License::Gpl30)
        .debug_info(build_debug_info(dirs))
        .debug_info_filename("acl-debug-info.txt")
        .developers([
            "zhenyan121 https://github.com/zhenyan121",
            &t!(
                "about-dev-borrow-checker",
                "rustc Borrow Checker (Strict Code Reviewer)"
            ),
            &t!("about-dev-cargo-clippy", "Cargo & Clippy (Unpaid Interns)"),
            &t!("about-dev-hairline", "My Hairline (Left the chat)"),
        ])
        .build();

    dialog.add_legal_section(
        &t!("about-disclaimer-title", "Disclaimer"),
        None,
        gtk::License::Custom,
        Some(&t!(
            "about-disclaimer-body",
            "NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT."
        )),
    );

    dialog.add_acknowledgement_section(
        Some(&t!("about-ack-services", "Services & Mirrors")),
        &[
            "BMCLAPI https://bmclapidoc.bangbang93.com",
            "Modrinth https://modrinth.com",
            "CurseForge https://www.curseforge.com",
            "Adoptium https://adoptium.net",
            "Azul Zulu https://www.azul.com",
        ],
    );

    dialog.add_acknowledgement_section(
        Some(&t!("about-ack-frameworks", "Built With")),
        &[
            "GTK https://www.gtk.org",
            "Libadwaita https://gnome.pages.gitlab.gnome.org/libadwaita",
            "Relm4 https://relm4.org",
        ],
    );

    dialog.present(Some(parent));
}

fn build_debug_info(dirs: &LauncherDirs) -> String {
    let session = std::env::var("XDG_SESSION_TYPE")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    let total_mem_mb = memory_info().total / (1024 * 1024);

    format!(
        "ACL: {}\n\
             OS: {} ({})\n\
             Flatpak: {}\n\
             Session: {}\n\
             GTK: {}.{}.{}\n\
             Libadwaita: {}.{}.{}\n\
             Memory: {} MB\n\
             Logs Dir: {}\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        is_flatpak(),
        session,
        gtk::major_version(),
        gtk::minor_version(),
        gtk::micro_version(),
        adw::major_version(),
        adw::minor_version(),
        adw::micro_version(),
        total_mem_mb,
        dirs.logs_dir().display(),
    )
}
