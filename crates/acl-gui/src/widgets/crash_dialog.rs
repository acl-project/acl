// SPDX-FileCopyrightText: 2026 The Adwaita Craft Launcher Authors
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{i18n::LocalizeError, t};
use acl_core::crash::{CrashContext, ExitReason};
use adw::prelude::*;
use relm4::adw;
use tracing::error;

fn format_exit_reason(reason: ExitReason) -> String {
    match reason {
        ExitReason::Code(code) => t!("crash-exit-code", "Exit code {code}", code = code),
        ExitReason::Signal(sig) => match ExitReason::signal_name(sig) {
            Some(name) => t!(
                "crash-exit-signal-named",
                "Terminated by signal {signal} ({name})",
                signal = sig,
                name = name
            ),
            None => t!(
                "crash-exit-signal",
                "Terminated by signal {signal}",
                signal = sig
            ),
        },

        ExitReason::Unknown => t!("crash-exit-unknown", "Unknown exit status"),
    }
}

fn build_export_filename(instance_id: &str) -> String {
    let timestamp = gtk::glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%Y%m%d-%H%M%S").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "latest".to_string());

    format!("acl-crash-{instance_id}-{timestamp}.zip")
}

fn build_description(ctx: &CrashContext) -> String {
    let reason_text = format_exit_reason(ctx.exit_reason);
    let notice = t!(
        "crash-dialog-help-notice",
        "If you need help from others, please export and send the logs instead of sending a screenshot of this window."
    );

    if ctx.exit_reason.is_sigkill() {
        let sigkill_hint = t!(
            "crash-dialog-sigkill-hint",
            "The process may have been killed by the system due to running out of memory."
        );
        format!(
            "{} · {reason_text}\n{sigkill_hint}\n\n{notice}",
            ctx.instance_name
        )
    } else {
        format!("{} · {reason_text}\n\n{notice}", ctx.instance_name)
    }
}

pub fn show_crash_dialog(parent: &impl IsA<gtk::Widget>, ctx: CrashContext) {
    let description = build_description(&ctx);
    let toast_overlay = adw::ToastOverlay::new();

    relm4::view! {
        dialog = adw::Dialog {
            set_title: &t!("crash-dialog-window-title", "Game Crashed"),
            set_content_width: 400,

            #[wrap(Some)]
            #[local_ref]
            set_child = &toast_overlay -> adw::ToastOverlay {
                #[wrap(Some)]
                set_child = &adw::StatusPage {
                add_css_class: "compact",
                set_icon_name: Some("dialog-warning-symbolic"),
                set_title: &t!("crash-dialog-heading", "Game Exited Abnormally"),
                set_description: Some(&description),

                    #[wrap(Some)]
                    set_child = &adw::Clamp {
                        set_maximum_size: 260,

                        #[wrap(Some)]
                        set_child = &gtk::Box {
                            set_orientation: gtk::Orientation::Vertical,
                            set_spacing: 8,
                            set_margin_top: 8,

                            #[name = "export_btn"]
                            gtk::Button {
                                add_css_class: "suggested-action",

                                adw::ButtonContent {
                                    set_icon_name: "document-save-symbolic",
                                    set_label: &t!("crash-dialog-button-export-logs", "Export Logs…"),
                                },
                            },

                            #[name = "open_log_btn"]
                            gtk::Button {
                                adw::ButtonContent {
                                    set_icon_name: "document-open-symbolic",
                                    set_label: &t!("crash-dialog-button-open-log", "Open Log"),
                                },
                            },

                            #[name = "close_btn"]
                                gtk::Button {
                                set_label: &t!("crash-dialog-button-close", "Close"),
                            },
                        },
                    },
                },
            },
        }
    }

    // Open Log
    {
        let log_path = ctx.primary_log_path();
        let parent_weak = parent.as_ref().downgrade();
        let toast_weak = toast_overlay.downgrade();

        open_log_btn.connect_clicked(move |_| {
            let file = gtk::gio::File::for_path(&log_path);
            let launcher = gtk::FileLauncher::new(Some(&file));
            let window = parent_weak
                .upgrade()
                .and_then(|w| w.root())
                .and_then(|r| r.downcast::<gtk::Window>().ok());
            let toast_weak = toast_weak.clone();

            launcher.launch(window.as_ref(), gtk::gio::Cancellable::NONE, move |res| {
                if let Err(err) = res {
                    error!("Failed to open crash log: {err}");
                    if let Some(overlay) = toast_weak.upgrade() {
                        overlay.add_toast(
                            adw::Toast::builder()
                                .title(&t!(
                                    "crash-dialog-error-open-log",
                                    "Failed to open log: {err}",
                                    err = err
                                ))
                                .use_markup(false)
                                .build(),
                        );
                    }
                }
            });
        });
    }

    // Export Logs
    {
        let parent_weak = parent.as_ref().downgrade();
        let toast_weak = toast_overlay.downgrade();
        let export_weak = export_btn.downgrade();

        export_btn.connect_clicked(move |_| {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(&t!(
                "crash-dialog-export-filter",
                "ZIP Archives (*.zip)"
            )));
            filter.add_suffix("zip");

            let filters = gtk::gio::ListStore::new::<gtk::FileFilter>();
            filters.append(&filter);

            let file_dialog = gtk::FileDialog::builder()
                .title(t!("crash-dialog-export-title", "Export Crash Logs"))
                .initial_name(build_export_filename(&ctx.instance_id))
                .filters(&filters)
                .default_filter(&filter)
                .build();

            let window = parent_weak
                .upgrade()
                .and_then(|w| w.root())
                .and_then(|r| r.downcast::<gtk::Window>().ok());

            let ctx = ctx.clone();
            let toast_weak = toast_weak.clone();
            let export_weak = export_weak.clone();

            file_dialog.save(window.as_ref(), gtk::gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else {
                    return;
                };
                let Some(dest) = file.path() else {
                    return;
                };

                if let Some(btn) = export_weak.upgrade() {
                    btn.set_sensitive(false);
                }

                gtk::glib::spawn_future_local(async move {
                    let export_res =
                        relm4::tokio::task::spawn_blocking(move || ctx.export_crash_bundle(&dest))
                            .await;

                    if let Some(btn) = export_weak.upgrade() {
                        btn.set_sensitive(true);
                    }

                    let msg = match export_res {
                        Ok(Ok(())) => t!(
                            "crash-dialog-export-success",
                            "Crash logs exported successfully."
                        ),
                        Ok(Err(err)) => {
                            error!("Failed to export crash logs: {err}");
                            t!(
                                "crash-dialog-export-failed",
                                "Failed to export crash logs: {err}",
                                err = err.to_i18n()
                            )
                        }
                        Err(err) => {
                            error!("Crash log export task failed: {err}");
                            t!(
                                "crash-dialog-export-failed",
                                "Failed to export crash logs: {err}",
                                err = err
                            )
                        }
                    };

                    if let Some(overlay) = toast_weak.upgrade() {
                        overlay
                            .add_toast(adw::Toast::builder().title(&msg).use_markup(false).build());
                    }
                });
            });
        });
    }

    // Close
    {
        let dialog_weak = dialog.downgrade();
        close_btn.connect_clicked(move |_| {
            if let Some(dialog) = dialog_weak.upgrade() {
                dialog.close();
            }
        });
    }

    dialog.present(Some(parent));
}
