//! Application menu bar: File / View.

use mega_ui::Ui;

use crate::app::{App, NavMode};

pub fn draw(ui: &mut Ui, app: &mut App) {
    ui.menu("File", |ui| {
        if ui.menu_item_icon("file", "New…").clicked() {
            app.request_new_dialog();
        }
        if ui.menu_item_icon("folder_open", "Open…").clicked() {
            app.request_open_dialog();
        }
        if ui.menu_item_icon("plus", "Import…").clicked() {
            app.request_upload_dialog();
        }
        ui.menu_separator();
        if ui.menu_item_icon("close", "Exit").clicked() {
            app.request_quit();
        }
    });

    ui.menu("View", |ui| {
        let tree = if app.nav_mode == NavMode::Tree {
            ui.menu_item_icon("check", "Tree").clicked()
        } else {
            ui.menu_item("Tree").clicked()
        };
        if tree {
            app.nav_mode = NavMode::Tree;
        }

        let table = if app.nav_mode == NavMode::Table {
            ui.menu_item_icon("check", "Table").clicked()
        } else {
            ui.menu_item("Table").clicked()
        };
        if table {
            app.nav_mode = NavMode::Table;
        }
    });
}
