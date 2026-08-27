//! Application state and selection / preview logic (no UI layout here).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use glam::Vec2;
use mega_ui::wgpu::UiRenderer;
use mega_ui::{DockNode, DockState, Ui};
use mega_file::{FileMeta, WriteFile};

use crate::archive::{self, OpenedArchive};
use crate::host::{DrawStats, FrameInput, Scene};
use crate::preview::{
    self, looks_like_material_kind, sniff_material, MaterialPreview, MeshPreview, Preview,
    PreviewReady, SkinPreview, PREVIEW_TEX_SLOT,
};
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
    /// Current virtual directory (`""` / `"/"` = root). Used by table nav + import target.
    pub table_dir: String,
    pub dock: DockState,
    /// Pending GPU upload for image preview.
    pending_tex: Option<(Vec<u8>, u32, u32)>,
    pub mesh_preview: MeshPreview,
    pub skin_preview: SkinPreview,
    pub material_preview: MaterialPreview,
    pub pointer: FrameInput,
    /// Bumped on each selection so stale worker results are ignored.
    preview_job: u64,
    preview_rx: Option<Receiver<(u64, PreviewReady)>>,
    pub open_request: bool,
    pub new_request: bool,
    pub upload_request: bool,
    pub quit: bool,
    pub rename_open: bool,
    pub rename_draft: String,
    pub kind_open: bool,
    pub kind_draft: String,
    pub delete_open: bool,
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
            mesh_preview: MeshPreview::new(),
            skin_preview: SkinPreview::new(),
            material_preview: MaterialPreview::new(),
            pointer: FrameInput::default(),
            preview_job: 0,
            preview_rx: None,
            open_request: false,
            new_request: false,
            upload_request: false,
            quit: false,
            rename_open: false,
            rename_draft: String::new(),
            kind_open: false,
            kind_draft: String::new(),
            delete_open: false,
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
                self.clear_selection();
                self.table_dir = "/".into();
                self.rename_open = false;
                self.kind_open = false;
                self.delete_open = false;
            }
            Err(e) => {
                self.status = format!("Failed to open {}: {e}", path.display());
                self.archive = None;
                self.clear_selection();
            }
        }
    }

    pub fn create_path(&mut self, path: &Path) {
        // Drop previous archive before truncating a path (incl. re-create same file).
        self.archive = None;
        self.clear_selection();
        self.table_dir = "/".into();
        self.rename_open = false;
        self.kind_open = false;
        self.delete_open = false;

        match OpenedArchive::create(path) {
            Ok(opened) => {
                self.status = format!("{} — new archive", opened.path.display());
                self.archive = Some(opened);
            }
            Err(e) => {
                self.status = format!("Failed to create {}: {e}", path.display());
            }
        }
    }

    pub fn request_open_dialog(&mut self) {
        self.open_request = true;
    }

    pub fn request_new_dialog(&mut self) {
        self.new_request = true;
    }

    pub fn request_upload_dialog(&mut self) {
        if self.archive.is_some() {
            self.upload_request = true;
        } else {
            self.status = "Open an archive first".into();
        }
    }

    pub fn request_quit(&mut self) {
        self.quit = true;
    }

    pub fn poll_dialogs(&mut self) {
        self.poll_new_dialog();
        self.poll_open_dialog();
        self.poll_upload_dialog();
    }

    fn poll_new_dialog(&mut self) {
        if !self.new_request {
            return;
        }
        self.new_request = false;
        let file = rfd::FileDialog::new()
            .add_filter("MegaFile", &["mgfl"])
            .set_file_name("untitled.mgfl")
            .save_file();
        let Some(path) = file else {
            return;
        };
        let path = ensure_mgfl_ext(path);
        self.create_path(&path);
    }

    fn poll_open_dialog(&mut self) {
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

    fn poll_upload_dialog(&mut self) {
        if !self.upload_request {
            return;
        }
        self.upload_request = false;
        let Some(src) = rfd::FileDialog::new().pick_file() else {
            return;
        };
        self.import_disk_file(&src);
    }

    pub fn clear_selection(&mut self) {
        self.preview_job = self.preview_job.wrapping_add(1);
        self.preview_rx = None;
        self.selected = None;
        self.selected_meta = None;
        self.preview = Preview::None;
        self.preview_text.clear();
        self.pending_tex = None;
        self.mesh_preview.clear();
        self.skin_preview.clear();
        self.material_preview.clear();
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
                self.table_dir = parent_dir(path);
                match data {
                    Ok(bytes) => self.start_preview(path, meta.kind.clone(), bytes),
                    Err(e) => {
                        self.preview_job = self.preview_job.wrapping_add(1);
                        self.preview_rx = None;
                        self.preview = Preview::Error(e.to_string());
                        self.preview_text.clear();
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

    /// Force-refresh selection (e.g. after rename target change).
    fn reload_selection(&mut self, path: &str) {
        self.selected = None;
        self.select_file(path);
    }

    fn start_preview(&mut self, path: &str, kind: String, bytes: Vec<u8>) {
        self.preview_job = self.preview_job.wrapping_add(1);
        let job = self.preview_job;
        self.preview = Preview::Loading;
        self.preview_text.clear();
        self.pending_tex = None;
        self.mesh_preview.clear();
        self.skin_preview.clear();
        self.material_preview.clear();

        let kind_l = kind.to_ascii_lowercase();
        let is_material = looks_like_material_kind(&kind_l) || sniff_material(&bytes);
        let tex_raw = if is_material {
            match preview::decode_material(&bytes) {
                Ok(file) => self
                    .archive
                    .as_ref()
                    .map(|arch| preview::collect_material_tex_raw(arch, path, &file))
                    .unwrap_or_default(),
                Err(_) => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let (tx, rx) = mpsc::channel();
        self.preview_rx = Some(rx);
        thread::spawn(move || {
            let ready = if is_material {
                match preview::build_material_ready(&bytes, tex_raw) {
                    Ok(data) => PreviewReady::Material(data),
                    Err(e) => PreviewReady::Error(e),
                }
            } else {
                preview::build_preview_ready(&kind, &bytes)
            };
            let _ = tx.send((job, ready));
        });
    }

    pub fn poll_preview_job(&mut self) {
        let Some(rx) = self.preview_rx.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok((job, ready)) => {
                self.preview_rx = None;
                if job != self.preview_job {
                    return;
                }
                self.apply_preview_ready(ready);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.preview_rx = None;
                if matches!(self.preview, Preview::Loading) {
                    self.preview = Preview::Error("preview worker died".into());
                }
            }
        }
    }

    fn apply_preview_ready(&mut self, ready: PreviewReady) {
        self.pending_tex = None;
        self.preview_text.clear();
        self.preview = match ready {
            PreviewReady::Unsupported { kind } => Preview::Unsupported { kind },
            PreviewReady::Text { body } => {
                self.preview_text = body;
                Preview::Text
            }
            PreviewReady::Image(img) => {
                self.pending_tex = Some((img.pixels, img.width, img.height));
                Preview::Image {
                    width: img.width,
                    height: img.height,
                    src_width: img.src_width,
                    src_height: img.src_height,
                }
            }
            PreviewReady::Mesh(mesh) => {
                let vertices = mesh.positions.len();
                let triangles = mesh.indices.len() / 3;
                self.mesh_preview.set_pending(mesh);
                Preview::Mesh {
                    vertices,
                    triangles,
                }
            }
            PreviewReady::Skin(file) => {
                let joints = file.inverse_bind.len();
                self.skin_preview.set_pending(file);
                Preview::Skin { joints }
            }
            PreviewReady::Material(data) => {
                let maps_found = data.maps_found;
                let maps_wanted = data.maps_wanted;
                self.material_preview.set_pending(data);
                Preview::Material {
                    maps_found,
                    maps_wanted,
                }
            }
            PreviewReady::Error(e) => Preview::Error(e),
        };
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

    pub fn begin_rename(&mut self) {
        let Some(path) = self.selected.clone() else {
            return;
        };
        self.rename_draft = path;
        self.rename_open = true;
    }

    pub fn begin_edit_kind(&mut self) {
        let Some(meta) = self.selected_meta.as_ref() else {
            return;
        };
        self.kind_draft = meta.kind.clone();
        self.kind_open = true;
    }

    pub fn begin_delete(&mut self) {
        if self.selected.is_some() {
            self.delete_open = true;
        }
    }

    pub fn confirm_rename(&mut self) -> Result<(), String> {
        let Some(from) = self.selected.clone() else {
            return Err("nothing selected".into());
        };
        let to = self.rename_draft.trim().to_string();
        if to.is_empty() {
            return Err("path is empty".into());
        }
        let Some(arch) = self.archive.as_ref() else {
            return Err("no archive".into());
        };
        arch.rename(&from, &to).map_err(|e| e.to_string())?;
        self.rename_open = false;
        self.refresh_status();
        self.reload_selection(&to);
        self.status = format!("renamed → {to}");
        Ok(())
    }

    pub fn confirm_edit_kind(&mut self) -> Result<(), String> {
        let Some(path) = self.selected.clone() else {
            return Err("nothing selected".into());
        };
        let kind = self.kind_draft.trim().to_string();
        if kind.is_empty() {
            return Err("kind is empty".into());
        }
        let Some(arch) = self.archive.as_ref() else {
            return Err("no archive".into());
        };
        arch.set_kind(&path, &kind).map_err(|e| e.to_string())?;
        self.kind_open = false;
        self.reload_selection(&path);
        self.status = format!("kind → {kind}");
        Ok(())
    }

    pub fn confirm_delete(&mut self) -> Result<(), String> {
        let Some(path) = self.selected.clone() else {
            return Err("nothing selected".into());
        };
        let Some(arch) = self.archive.as_ref() else {
            return Err("no archive".into());
        };
        arch.delete(&path).map_err(|e| e.to_string())?;
        self.delete_open = false;
        self.clear_selection();
        self.refresh_status();
        self.status = format!("deleted {path}");
        Ok(())
    }

    fn import_disk_file(&mut self, src: &Path) {
        let Some(arch) = self.archive.as_ref() else {
            self.status = "Open an archive first".into();
            return;
        };
        let name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        let dest = archive::join_dir(&self.table_dir, name);
        let kind = guess_kind(src);
        let data = match std::fs::read(src) {
            Ok(d) => d,
            Err(e) => {
                self.status = format!("read {}: {e}", src.display());
                return;
            }
        };
        match arch.write_file(WriteFile::new(&dest, kind, data).overwrite(true)) {
            Ok(()) => {
                self.refresh_status();
                self.reload_selection(&dest);
                self.status = format!("imported {dest}");
            }
            Err(e) => {
                self.status = format!("import failed: {e}");
            }
        }
    }

    fn refresh_status(&mut self) {
        if let Some(arch) = self.archive.as_ref() {
            let n = arch.file_count();
            self.status = format!("{} — {n} files", arch.path.display());
        }
    }
}

fn parent_dir(path: &str) -> String {
    let path = path.trim_end_matches('/');
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].into(),
    }
}

fn guess_kind(path: &Path) -> String {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "tga" => "image/x-tga",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "txt" | "log" | "md" => "text/plain",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "csv" => "text/csv",
        "js" => "text/javascript",
        "ts" => "text/typescript",
        "json" => "application/json",
        "xml" => "application/xml",
        "toml" => "application/toml",
        "yaml" | "yml" => "application/yaml",
        "mesh" => "mega-render/mesh",
        "skin" => "mega-render/skin",
        "mat" | "material" => "mega-render/material",
        "" => "application/octet-stream",
        other => other,
    }
    .into()
}

fn ensure_mgfl_ext(path: PathBuf) -> PathBuf {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("mgfl") => path,
        _ => path.with_extension("mgfl"),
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
        ui.set_scale(1.1);
        ui.load_builtin_icons();
    }

    fn begin_frame(state: &mut Self, input: &FrameInput) {
        state.pointer = input.clone();
    }

    fn build(ui: &mut Ui, state: &mut Self, viewport: Vec2, _dt: f32, _stats: DrawStats) -> bool {
        state.poll_dialogs();
        state.poll_preview_job();
        ui::draw(ui, state, viewport);
        if matches!(state.preview, Preview::Loading)
            || state.mesh_preview.interacting()
            || state.skin_preview.interacting()
            || state.material_preview.interacting()
        {
            ui.request_repaint();
        }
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

    fn render_scene(
        state: &mut Self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut UiRenderer,
    ) {
        let mesh_active = matches!(state.preview, Preview::Mesh { .. });
        state
            .mesh_preview
            .sync_and_render(device, queue, renderer, mesh_active);
        let skin_active = matches!(state.preview, Preview::Skin { .. });
        state
            .skin_preview
            .sync_and_render(device, queue, renderer, skin_active);
        let material_active = matches!(state.preview, Preview::Material { .. });
        state
            .material_preview
            .sync_and_render(device, queue, renderer, material_active);
    }

    fn want_quit(state: &Self) -> bool {
        state.quit
    }
}

// Re-export helpers used by UI.
pub use archive::{file_name, format_size, format_time, join_dir};
