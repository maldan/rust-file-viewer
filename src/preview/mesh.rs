//! `mega-render/mesh` blob → wireframe scene for the preview pane.

use glam::Vec2;
use mega_render::{
    DebugView, Material, Mesh, Node, Scene as RenderScene, Transform, Visualizer, WgpuVisualizer,
};
use mega_ui::wgpu::UiRenderer;
use mega_ui::Rect;

use crate::host::FrameInput;
use crate::preview::orbit_view::{NavState, OrbitCam, SceneTarget};

pub fn looks_like_mesh_kind(kind: &str) -> bool {
    let k = kind.trim().to_ascii_lowercase();
    k == "mega-render/mesh"
        || k == "application/x-mega-mesh"
        || k == "mesh"
        || k.ends_with("/mesh")
}

pub fn sniff_mesh(data: &[u8]) -> bool {
    data.len() >= 4 && data.starts_with(b"MESH")
}

pub fn decode_mesh(data: &[u8]) -> Result<Mesh, String> {
    Mesh::from_bytes(data).map_err(|e| e.to_string())
}

/// GPU + CPU scene for the mesh preview (created lazily on the UI thread).
pub struct MeshPreviewGpu {
    visualizer: WgpuVisualizer,
    target: SceneTarget,
    scene: RenderScene,
    cam: OrbitCam,
    grid_half: f32,
    grid_step: f32,
    nav: NavState,
    mesh_epoch: u64,
}

impl MeshPreviewGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut UiRenderer) -> Self {
        let mut visualizer =
            WgpuVisualizer::new(device, queue, wgpu::TextureFormat::Rgba8UnormSrgb);
        visualizer.set_debug_view(DebugView::Wireframe);
        let target = SceneTarget::new(device, 1, 1, "mesh preview");
        target.bind(device, renderer);
        visualizer.ensure_target(1, 1);
        Self {
            visualizer,
            target,
            scene: RenderScene::new(),
            cam: OrbitCam::fit(&[]),
            grid_half: 2.5,
            grid_step: 0.25,
            nav: NavState::new(),
            mesh_epoch: 1,
        }
    }

    pub fn load_mesh(&mut self, mut mesh: Mesh) {
        let cam = OrbitCam::fit(&mesh.positions);
        // World-fixed grid like model-rig (`debug.grid(Vec3::ZERO, …)`). Size follows the mesh.
        let radius = cam.distance() * 0.45;
        self.grid_half = radius.max(0.5) * 3.0;
        self.grid_step = (self.grid_half / 10.0).max(0.01);
        self.cam = cam;
        self.nav.reset_drag();

        // Store handles restart at (0, 0). Visualizer keys GPU meshes by handle+version,
        // so two decoded blobs both at version 1 would skip the upload.
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        mesh.version = self.mesh_epoch;

        let mut scene = RenderScene::new();
        scene.lights.clear();
        let h_mesh = scene.meshes.insert(mesh);
        let h_mat = scene
            .materials
            .insert(Material::new([0.55, 0.55, 0.58, 1.0], 0.0, 0.8));
        scene.nodes.insert(Node {
            id: Node::new_id(),
            name: "mesh".into(),
            parent: None,
            local: Transform::default(),
            mesh: Some(h_mesh),
            material: Some(h_mat),
            skin: None,
            visible: true,
        });
        self.cam.apply(&mut scene);
        self.visualizer.clear_scene_gpu_cache();
        self.scene = scene;
    }

    pub fn set_viewport(&mut self, size: Vec2) {
        self.nav.viewport = size;
    }

    pub fn navigate(&mut self, hovered: bool, rect: Rect, input: &FrameInput) {
        self.nav.navigate(&mut self.cam, hovered, rect, input);
    }

    pub fn interacting(&self) -> bool {
        self.nav.interacting()
    }

    pub fn render(&mut self, device: &wgpu::Device, renderer: &mut UiRenderer) {
        let w = self.nav.viewport.x.round().max(1.0) as u32;
        let h = self.nav.viewport.y.round().max(1.0) as u32;
        self.target.resize(device, w, h, "mesh preview");
        self.target.bind(device, renderer);
        self.visualizer.ensure_target(w, h);
        self.visualizer.set_debug_view(DebugView::Wireframe);

        self.cam.apply(&mut self.scene);
        let dbg = &mut self.scene.debug;
        dbg.clear();
        dbg.grid(
            glam::Vec3::ZERO,
            self.grid_half,
            self.grid_step,
            [0.22, 0.22, 0.24, 0.10],
            4,
            [0.28, 0.28, 0.30, 0.28],
        );
        dbg.axes(
            glam::Vec3::ZERO,
            (self.grid_half * 0.25).max(self.grid_step * 2.0),
        );

        self.visualizer.sync(&self.scene);
        let aspect = w as f32 / h as f32;
        self.visualizer
            .render_to(&self.scene, aspect, &self.target.render_view);
    }
}

/// Owns the wgpu visualizer across selection changes (pipelines are expensive).
pub struct MeshPreview {
    gpu: Option<MeshPreviewGpu>,
    pending: Option<Mesh>,
    viewport: Vec2,
}

impl MeshPreview {
    pub fn new() -> Self {
        Self {
            gpu: None,
            pending: None,
            viewport: Vec2::ONE,
        }
    }

    pub fn clear(&mut self) {
        self.pending = None;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.scene = RenderScene::new();
            gpu.nav.reset_drag();
        }
    }

    pub fn set_pending(&mut self, mesh: Mesh) {
        self.pending = Some(mesh);
    }

    pub fn set_viewport(&mut self, size: Vec2) {
        self.viewport = size;
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.set_viewport(size);
        }
    }

    pub fn navigate(&mut self, hovered: bool, rect: Rect, input: &FrameInput) {
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.navigate(hovered, rect, input);
        }
    }

    pub fn interacting(&self) -> bool {
        self.gpu.as_ref().is_some_and(|g| g.interacting())
    }

    pub fn sync_and_render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut UiRenderer,
        active: bool,
    ) {
        if !active {
            return;
        }
        if self.gpu.is_none() {
            self.gpu = Some(MeshPreviewGpu::new(device, queue, renderer));
        }
        let gpu = self.gpu.as_mut().unwrap();
        gpu.set_viewport(self.viewport);
        if let Some(mesh) = self.pending.take() {
            gpu.load_mesh(mesh);
        }
        gpu.render(device, renderer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_matches_mega_render_mesh() {
        assert!(looks_like_mesh_kind("mega-render/mesh"));
        assert!(looks_like_mesh_kind("MESH"));
        assert!(looks_like_mesh_kind("application/x-mega-mesh"));
        assert!(!looks_like_mesh_kind("image/png"));
    }

    #[test]
    fn sniff_magic() {
        assert!(sniff_mesh(b"MESH...."));
        assert!(!sniff_mesh(b"PNG"));
    }
}
