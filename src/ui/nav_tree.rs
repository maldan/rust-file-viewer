use glam::Vec2;
use mega_ui::{ScrollAxes, Ui};
use mega_file::ListItem;

use crate::app::{file_name, join_dir, App};

pub fn draw(ui: &mut Ui, app: &mut App, width: f32, height: f32) {
    if app.archive.is_none() {
        ui.label("No archive open");
        return;
    }

    let mut select: Option<String> = None;
    let mut selected = app.selected.clone();

    {
        let arch = app.archive.as_ref().unwrap();
        let root_items = arch.list_dir("/").unwrap_or_default();
        ui.scroll_area(
            "nav_tree",
            Vec2::new(width, height),
            ScrollAxes::Vertical,
            |ui| {
                ui.tree_scope(&mut selected, |ui| {
                    draw_level(ui, arch, "/", &root_items, &mut select);
                });
            },
        );
    }

    if let Some(path) = select {
        app.select_file(&path);
        ui.request_repaint();
    } else if selected != app.selected {
        if let Some(path) = selected {
            app.select_file(&path);
            ui.request_repaint();
        }
    }
}

fn draw_level(
    ui: &mut Ui,
    arch: &crate::archive::OpenedArchive,
    dir: &str,
    items: &[ListItem],
    select: &mut Option<String>,
) {
    for item in items {
        match item {
            ListItem::Dir(d) => {
                let child_dir = join_dir(dir, &d.name);
                let id = format!("dir:{child_dir}");
                let children = arch.list_dir(&child_dir).unwrap_or_default();
                ui.tree_node_icon_open(&id, "folder", &d.name, true, |ui| {
                    draw_level(ui, arch, &child_dir, &children, select);
                });
            }
            ListItem::File(meta) => {
                let name = file_name(&meta.path);
                let id = meta.path.clone();
                let resp = ui.tree_leaf_icon(&id, "file", name);
                if resp.clicked() {
                    *select = Some(meta.path.clone());
                }
            }
        }
    }
}
