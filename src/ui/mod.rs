//! UI layout modules — keep widgets out of `app.rs`.

mod menu_bar;
mod modals;
mod nav_table;
mod nav_tree;
mod preview_panel;

use glam::Vec2;
use mega_ui::{DockNode, DockState, Ui};

use crate::app::{App, NavMode};

pub fn draw(ui: &mut Ui, app: &mut App, viewport: Vec2) {
    let scale = ui.scale();
    let menu_h = 28.0 * scale;
    let status_h = 24.0 * scale;

    ui.menu_bar(|ui| {
        menu_bar::draw(ui, app);
    });

    let dock_size = Vec2::new(viewport.x, (viewport.y - menu_h - status_h).max(1.0));

    let mut dock = std::mem::replace(
        &mut app.dock,
        DockState::new(DockNode::leaf(&["tmp"])),
    );
    ui.dock_space("main", dock_size, &mut dock, |ui, tab| match tab {
        "Navigator" => {
            let size = ui.available_size();
            match app.nav_mode {
                NavMode::Tree => nav_tree::draw(ui, app, size.x, size.y),
                NavMode::Table => nav_table::draw(ui, app, size.x, size.y),
            }
        }
        "Preview" => {
            let size = ui.available_size();
            preview_panel::draw(ui, app, size.x, size.y);
        }
        _ => {}
    });
    app.dock = dock;

    modals::draw(ui, app);

    ui.status_bar(|ui| {
        ui.label(&app.status.clone());
    });
}
