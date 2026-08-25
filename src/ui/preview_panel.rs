use glam::Vec2;
use mega_ui::Ui;

use crate::app::{format_size, format_time, App};
use crate::preview::{Preview, PREVIEW_TEX_SLOT};

enum View {
    Empty,
    Loading,
    Unsupported(String),
    Error(String),
    Text,
    Image { w: u32, h: u32, src_w: u32, src_h: u32 },
}

pub fn draw(ui: &mut Ui, app: &mut App, width: f32, height: f32) {
    let Some(meta) = app.selected_meta.clone() else {
        ui.label("Select a file");
        return;
    };

    ui.horizontal(|ui| {
        ui.label(&meta.path);
        if ui.icon_button("preview_rename", "edit", false) {
            app.begin_rename();
        }
        if ui.icon_button("preview_delete", "delete", false) {
            app.begin_delete();
        }
    });
    ui.horizontal(|ui| {
        ui.label(&format!("kind: {}", meta.kind));
        if ui.icon_button("preview_edit_kind", "edit", false) {
            app.begin_edit_kind();
        }
        ui.label(&format!("size: {}", format_size(meta.size)));
        ui.label(&format!("created: {}", format_time(meta.created_at)));
        ui.label(&format!("updated: {}", format_time(meta.updated_at)));
    });
    ui.separator();

    let rest = (height - 56.0 * ui.scale()).max(80.0);
    let view = match &app.preview {
        Preview::None => View::Empty,
        Preview::Loading => View::Loading,
        Preview::Unsupported { kind } => View::Unsupported(kind.clone()),
        Preview::Error(e) => View::Error(e.clone()),
        Preview::Text => View::Text,
        Preview::Image {
            width,
            height,
            src_width,
            src_height,
        } => View::Image {
            w: *width,
            h: *height,
            src_w: *src_width,
            src_h: *src_height,
        },
    };

    match view {
        View::Empty => {
            ui.label("(empty)");
        }
        View::Loading => {
            ui.label("Loading preview…");
        }
        View::Unsupported(kind) => {
            ui.label(&format!("отображение не поддерживается (kind: {kind})"));
        }
        View::Error(e) => {
            ui.label(&format!("preview error: {e}"));
        }
        View::Text => {
            ui.text_area(
                "preview_text",
                &mut app.preview_text,
                Vec2::new(width, rest),
            );
        }
        View::Image { w, h, src_w, src_h } => {
            if src_w != w || src_h != h {
                ui.label(&format!("{src_w}×{src_h} → preview {w}×{h}"));
            } else {
                ui.label(&format!("{w}×{h}"));
            }
            let avail = ui.available_size();
            let max_w = avail.x.max(1.0);
            let max_h = rest.max(1.0);
            let (dw, dh) = fit(w as f32, h as f32, max_w, max_h);
            ui.texture(PREVIEW_TEX_SLOT, Vec2::new(dw, dh));
        }
    }
}

fn fit(w: f32, h: f32, max_w: f32, max_h: f32) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 {
        return (max_w, max_h);
    }
    let s = (max_w / w).min(max_h / h).min(1.0);
    (w * s, h * s)
}
