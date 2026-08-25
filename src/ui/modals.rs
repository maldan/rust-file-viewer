//! Modal dialogs: rename key, edit kind, delete confirm.

use glam::Vec2;
use mega_ui::{Ui, Window};

use crate::app::App;

pub fn draw(ui: &mut Ui, app: &mut App) {
    draw_rename(ui, app);
    draw_edit_kind(ui, app);
    draw_delete(ui, app);
}

fn draw_rename(ui: &mut Ui, app: &mut App) {
    if !app.rename_open {
        return;
    }

    let mut apply = false;
    let mut cancel = false;
    let mut err: Option<String> = None;

    ui.modal(
        Window::new("Rename key")
            .size(Vec2::new(420.0, 160.0))
            .open(&mut app.rename_open),
        |ui| {
            ui.label("New archive path (key):");
            ui.text_input("rename_path", &mut app.rename_draft);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                if ui
                    .button_with("rename_ok", |ui| {
                        ui.icon("edit", 14.0);
                        ui.label("Rename");
                    })
                    .clicked()
                {
                    apply = true;
                }
            });
        },
    );

    if cancel {
        ui.close_modal();
        app.rename_open = false;
        return;
    }
    if apply {
        match app.confirm_rename() {
            Ok(()) => {
                ui.close_modal();
                ui.notify_success("Renamed");
                ui.request_repaint();
            }
            Err(e) => {
                err = Some(e);
                app.rename_open = true;
            }
        }
    }
    if let Some(e) = err {
        ui.notify_error(e);
    }
}

fn draw_edit_kind(ui: &mut Ui, app: &mut App) {
    if !app.kind_open {
        return;
    }

    let mut apply = false;
    let mut cancel = false;
    let mut err: Option<String> = None;

    ui.modal(
        Window::new("Edit kind")
            .size(Vec2::new(420.0, 160.0))
            .open(&mut app.kind_open),
        |ui| {
            ui.label("Kind (MIME-like, e.g. image/png):");
            ui.text_input("edit_kind", &mut app.kind_draft);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                if ui
                    .button_with("kind_ok", |ui| {
                        ui.icon("edit", 14.0);
                        ui.label("Save");
                    })
                    .clicked()
                {
                    apply = true;
                }
            });
        },
    );

    if cancel {
        ui.close_modal();
        app.kind_open = false;
        return;
    }
    if apply {
        match app.confirm_edit_kind() {
            Ok(()) => {
                ui.close_modal();
                ui.notify_success("Kind updated");
                ui.request_repaint();
            }
            Err(e) => {
                err = Some(e);
                app.kind_open = true;
            }
        }
    }
    if let Some(e) = err {
        ui.notify_error(e);
    }
}

fn draw_delete(ui: &mut Ui, app: &mut App) {
    if !app.delete_open {
        return;
    }

    let path = app.selected.clone().unwrap_or_default();
    let mut confirmed = false;
    let mut cancel = false;

    ui.modal(
        Window::new("Delete file")
            .size(Vec2::new(360.0, 150.0))
            .open(&mut app.delete_open),
        |ui| {
            ui.horizontal(|ui| {
                ui.icon_colored("warning", 18.0, [0.95, 0.72, 0.18, 1.0]);
                ui.label("Delete this file from the archive?");
            });
            ui.label(&path);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                if ui
                    .button_with("confirm_del", |ui| {
                        ui.icon("delete", 14.0);
                        ui.label("Delete");
                    })
                    .clicked()
                {
                    confirmed = true;
                }
            });
        },
    );

    if cancel {
        ui.close_modal();
        app.delete_open = false;
        return;
    }
    if confirmed {
        match app.confirm_delete() {
            Ok(()) => {
                ui.close_modal();
                ui.notify_warn("Deleted");
                ui.request_repaint();
            }
            Err(e) => {
                app.delete_open = true;
                ui.notify_error(e);
            }
        }
    }
}
