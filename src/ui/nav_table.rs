use glam::Vec2;
use mega_ui::{ScrollAxes, TableColumn, Ui};
use mega_file::ListItem;

use crate::app::{file_name, format_size, format_time, join_dir, App};

pub fn draw(ui: &mut Ui, app: &mut App, width: f32, height: f32) {
    if app.archive.is_none() {
        ui.label("No archive open");
        return;
    }

    let dir = app.table_dir.clone();
    let selected = app.selected.clone();
    let items = app
        .archive
        .as_ref()
        .unwrap()
        .list_dir(&dir)
        .unwrap_or_default();

    ui.label(&format!("dir: {dir}"));

    let mut nav_dir: Option<String> = None;
    let mut go_up = false;
    let mut select: Option<String> = None;

    ui.scroll_area(
        "nav_table",
        Vec2::new(width, (height - 22.0 * ui.scale()).max(40.0)),
        ScrollAxes::Vertical,
        |ui| {
            ui.table(
                "entries",
                &[
                    TableColumn {
                        name: "Name",
                        width: 3.0,
                    },
                    TableColumn {
                        name: "Kind",
                        width: 1.2,
                    },
                    TableColumn {
                        name: "Size",
                        width: 1.0,
                    },
                    TableColumn {
                        name: "Created",
                        width: 1.8,
                    },
                ],
                |ui| {
                    if dir != "/" && !dir.is_empty() {
                        if ui
                            .table_row(|ui| {
                                ui.table_cell(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.icon("folder", 14.0);
                                        ui.label("..");
                                    });
                                });
                                ui.table_cell(|ui| ui.label(""));
                                ui.table_cell(|ui| ui.label(""));
                                ui.table_cell(|ui| ui.label(""));
                            })
                            .clicked()
                        {
                            go_up = true;
                        }
                    }

                    for item in &items {
                        match item {
                            ListItem::Dir(d) => {
                                let child = join_dir(&dir, &d.name);
                                let name = d.name.clone();
                                let size = format_size(d.size);
                                if ui
                                    .table_row(|ui| {
                                        ui.table_cell(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.icon("folder", 14.0);
                                                ui.label(&name);
                                            });
                                        });
                                        ui.table_cell(|ui| ui.label("dir"));
                                        ui.table_cell(|ui| ui.label(&size));
                                        ui.table_cell(|ui| ui.label("—"));
                                    })
                                    .clicked()
                                {
                                    nav_dir = Some(child);
                                }
                            }
                            ListItem::File(meta) => {
                                let name = file_name(&meta.path).to_string();
                                let kind = meta.kind.clone();
                                let size = format_size(meta.size);
                                let created = format_time(meta.created_at);
                                let path = meta.path.clone();
                                let is_sel = selected.as_deref() == Some(path.as_str());
                                if ui
                                    .table_row_selected(is_sel, |ui| {
                                        ui.table_cell(|ui| {
                                            ui.horizontal(|ui| {
                                                ui.icon("file", 14.0);
                                                ui.label(&name);
                                            });
                                        });
                                        ui.table_cell(|ui| ui.label(&kind));
                                        ui.table_cell(|ui| ui.label(&size));
                                        ui.table_cell(|ui| ui.label(&created));
                                    })
                                    .clicked()
                                {
                                    select = Some(path);
                                }
                            }
                        }
                    }
                },
            );
        },
    );

    let mut dirty = false;
    if go_up {
        app.table_go_up();
        dirty = true;
    } else if let Some(d) = nav_dir {
        app.enter_table_dir(d);
        dirty = true;
    }
    if let Some(path) = select {
        app.select_file(&path);
        dirty = true;
    }
    if dirty {
        // State changed after this frame's draw — need another frame to show it.
        ui.request_repaint();
    }
}
