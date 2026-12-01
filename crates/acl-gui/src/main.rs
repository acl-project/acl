// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

pub mod app;
pub mod i18n;
pub mod i18n_errors_gen;
pub mod icon_cache;
pub mod install;
pub mod pages;
pub mod skin;
pub mod widgets;

mod cache;
use std::{path::Path, process::ExitCode};

use acl_core::LauncherDirs;
use relm4::adw;

use tracing::{error, info};
use tracing_appender::{
    non_blocking::WorkerGuard,
    rolling::{RollingFileAppender, Rotation},
};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};

use crate::app::AppModel;

pub const APP_ID: &str = "io.github.acl_project.AdwaitaCraftLauncher";

fn init_logging(logs_dir: &Path) -> Option<WorkerGuard> {
    let mut filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    // Avoid logging update_cmd_with_view framework logs and full reqwest request bodies, as they may contain sensitive information.
    for directive in ["relm4=warn", "reqwest=warn", "hyper=warn"] {
        if let Ok(parsed) = directive.parse() {
            filter = filter.add_directive(parsed);
        }
    }

    let stdout_layer = fmt::layer();

    let file_appender = std::fs::create_dir_all(logs_dir)
        .map_err(|err| err.to_string())
        .and_then(|()| {
            RollingFileAppender::builder()
                .rotation(Rotation::DAILY)
                .filename_prefix("acl")
                .filename_suffix("log")
                .max_log_files(7)
                .build(logs_dir)
                .map_err(|err| err.to_string())
        });

    let (file_layer, guard) = match file_appender {
        Ok(appender) => {
            let (non_blocking, guard) = tracing_appender::non_blocking(appender);
            let layer = fmt::layer().with_ansi(false).with_writer(non_blocking);
            (Some(layer), Some(guard))
        }
        Err(err) => {
            eprintln!("Failed to initialize file logging: {err}");
            (None, None)
        }
    };

    tracing_subscriber::registry()
        .with(filter)
        .with(stdout_layer)
        .with(file_layer)
        .init();

    guard
}

fn register_icons() {
    let bytes =
        gtk::glib::Bytes::from_static(include_bytes!(concat!(env!("OUT_DIR"), "/acl.gresource")));
    match gtk::gio::Resource::from_data(&bytes) {
        Ok(resource) => gtk::gio::resources_register(&resource),
        Err(err) => {
            error!("Failed to register embedded icon resources: {err}");
            return;
        }
    }

    if let Some(display) = gtk::gdk::Display::default() {
        gtk::IconTheme::for_display(&display)
            .add_resource_path("/io/github/acl_project/AdwaitaCraftLauncher/icons");
    }
}

fn main() -> ExitCode {
    let dirs = match LauncherDirs::new() {
        Ok(dirs) => dirs,
        Err(err) => {
            eprintln!("Failed to resolve launcher directories: {err}");
            return ExitCode::FAILURE;
        }
    };

    // Retain the guard for the entire lifetime of the program; do not bind to `_`.
    let _log_guard = init_logging(&dirs.logs_dir());

    info!("Starting Adwaita Craft Launcher");

    if let Err(err) = adw::init() {
        error!("Failed to initialize libadwaita: {err}");
        return ExitCode::FAILURE;
    }

    register_icons();

    let app = relm4::RelmApp::new(APP_ID);

    // Load the global stylesheet embedded at compile time.
    relm4::set_global_css(include_str!("style.css"));

    let rt = match relm4::tokio::runtime::Runtime::new() {
        Ok(rt) => rt,
        Err(err) => {
            error!("Failed to initialize Tokio runtime: {err}");
            return ExitCode::FAILURE;
        }
    };
    let _guard = rt.enter();

    app.run::<AppModel>(dirs);

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::APP_ID;

    #[test]
    fn test_embedded_gresource_contains_expected_icons() {
        let bytes = gtk::glib::Bytes::from_static(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/acl.gresource"
        )));
        let resource =
            gtk::gio::Resource::from_data(&bytes).expect("embedded gresource should load");

        let app_icon =
            format!("/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/apps/{APP_ID}.svg");
        let expected_paths = [
            app_icon.as_str(),
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-grass-block.svg",
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-dirt.svg",
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-fabric.svg",
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-forge.svg",
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-neoforge.svg",
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-quilt.svg",
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-default-avatar.svg",
            "/io/github/acl_project/AdwaitaCraftLauncher/icons/scalable/actions/acl-java-symbolic.svg",
        ];

        for path in expected_paths {
            let data = resource
                .lookup_data(path, gtk::gio::ResourceLookupFlags::NONE)
                .unwrap_or_else(|err| panic!("missing icon resource '{path}': {err}"));
            assert!(
                !data.is_empty(),
                "icon resource '{path}' should not be empty"
            );
        }
    }
}
