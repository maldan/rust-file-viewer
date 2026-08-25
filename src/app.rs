//! Application state and selection / preview logic (no UI layout here).

use std::path::{Path, PathBuf};

use glam::Vec2;
use mega_ui::wgpu::UiRenderer;
use mega_ui::{DockNode, DockState, Ui};
use megafile::FileMeta;

use crate::archive::{self, OpenedArchive};
use crate::host::{DrawStats, Scene};
use crate::preview::{self, Preview, PREVIEW_TEX_SLOT};
use crate::ui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NavMode {
    Tree,
    Table,
}

pub struct App {
    pub archive: Option<OpenedArchive>,
    pub status: String,
    pub nav_mode: NavMode,
    /// Selected entry path inside the archive (file only).
    pub selected: Option<String>,
    pub selected_meta: Option<FileMeta>,
    pub preview: Preview,
    /// Mutable buffer for text preview widget.
    pub preview_text: String,
    /// Table mode: current virtual directory (`""` / `"/"` = root).
    pub table_dir: String,
    pub dock: DockState,
    /// Pending GPU upload for image preview.
    pending_tex: Option<(Vec<u8>, u32, u32)>,
    pub open_request: bool,
    pub quit: bool,
}

impl App {
    pub fn new(initial: Option<PathBuf>) -> Self {
        let mut app = Self {
            archive: None,
            status: "Open a .mgfl file".into(),
            nav_mode: NavMode::Tree,
            selected: None,
            selected_meta: None,
            preview: Preview::None,
            preview_text: String::new(),
            table_dir: "/".into(),
            dock: DockState::new(DockNode::split_h(
                0.42,
                DockNode::leaf(&["Navigator"]),
                DockNode::leaf(&["Preview"]),
            )),
            pending_tex: None,
            open_request: false,
            quit: false,
        };
        if let Some(path) = initial {
            app.open_path(&path);
        }
        app
    }

    pub fn open_path(&mut self, path: &Path) {
        match OpenedArchive::open(path) {
            Ok(opened) => {
                let n = opened.file_count();
                self.status = format!("{} — {n} files", opened.path.display());
                self.archive = Some(opened);
                self.selected = None;
                self.selected_meta = None;
                self.preview = Preview::None;
                self.pending_tex = None;
                self.table_dir = "/".into();
            }
            Err(e) => {
                self.status = format!("Failed to open {}: {e}", path.display());
                self.archive = None;
                self.clear_selection();
            }
        }
    }

    pub fn request_open_dialog(&mut self) {
        self.open_request = true;
    }

    pub fn request_quit(&mut self) {
        self.quit = true;
    }

    pub fn poll_open_dialog(&mut self) {
        if !self.open_request {
            return;
        }
        self.open_request = false;
        let file = rfd::FileDialog::new()
            .add_filter("MegaFile", &["mgfl"])
            .pick_file();
        if let Some(path) = file {
            self.open_path(&path);
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_meta = None;
        self.preview = Preview::None;
        self.preview_text.clear();
        self.pending_tex = None;
    }

    pub fn select_file(&mut self, path: &str) {
        let Some(arch) = self.archive.as_ref() else {
            return;
        };
        if self.selected.as_deref() == Some(path) {
            return;
        }
        match arch.meta(path) {
            Ok(meta) => {
                let data = arch.read_all(path);
                self.selected = Some(path.to_string());
                self.selected_meta = Some(meta.clone());
                match data {
                    Ok(bytes) => {
                        let preview = preview::build_preview(&meta.kind, &bytes);
                        self.set_preview(preview);
                    }
                    Err(e) => {
                        self.preview = Preview::Error(e.to_string());
                        self.pending_tex = None;
                    }
                }
            }
            Err(e) => {
                self.status = format!("meta {path}: {e}");
                self.clear_selection();
            }
        }
    }

    fn set_preview(&mut self, preview: Preview) {
        self.pending_tex = None;
        self.preview_text.clear();
        match &preview {
            Preview::Image { rgba } => {
                self.pending_tex = Some((rgba.pixels.clone(), rgba.width, rgba.height));
            }
            Preview::Text { body } => {
                self.preview_text = body.clone();
            }
            _ => {}
        }
        self.preview = preview;
    }

    pub fn enter_table_dir(&mut self, dir: String) {
        self.table_dir = dir;
    }

    pub fn table_go_up(&mut self) {
        let d = self.table_dir.trim_end_matches('/');
        if d.is_empty() || d == "/" {
            self.table_dir = "/".into();
            return;
        }
        if let Some(i) = d.rfind('/') {
            let parent = if i == 0 { "/" } else { &d[..i] };
            self.table_dir = parent.into();
        } else {
            self.table_dir = "/".into();
        }
    }
}

impl Scene for App {
    fn title() -> &'static str {
        "MegaFile Viewer"
    }

    fn window_size() -> (f64, f64) {
        (1180.0, 740.0)
    }

    fn init(ui: &mut Ui) {
        ui.load_builtin_icons();
    }

    fn build(ui: &mut Ui, state: &mut Self, viewport: Vec2, _dt: f32, _stats: DrawStats) -> bool {
        state.poll_open_dialog();
        ui::draw(ui, state, viewport);
        false
    }

    fn sync_gpu(
        state: &mut Self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut UiRenderer,
    ) {
        if let Some((pixels, w, h)) = state.pending_tex.take() {
            renderer.set_texture_rgba(device, queue, PREVIEW_TEX_SLOT, &pixels, w, h, "preview");
        }
    }

    fn want_quit(state: &Self) -> bool {
        state.quit
    }
}

// Re-export helpers used by UI.
pub use archive::{file_name, format_size, format_time, join_dir};
