//! `mega-render/mesh` blob → wireframe scene for the preview pane.

use std::f32::consts::PI;

use glam::{Vec2, Vec3};
use mega_render::{
    Camera, DebugView, Material, Mesh, Node, Scene as RenderScene, Transform, Visualizer,
    WgpuVisualizer,
};
use mega_ui::wgpu::UiRenderer;
use mega_ui::Rect;

use crate::host::FrameInput;
use crate::preview::PREVIEW_TEX_SLOT;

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

/// Copied from `model-rig` `framework.rs` (`OrbitCam`). Camera only — mesh/grid stay in world space.
#[derive(Clone, Copy)]
struct OrbitCam {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
}

impl OrbitCam {
    fn fit(positions: &[[f32; 3]]) -> Self {
        let (min, max) = aabb(positions).unwrap_or((Vec3::splat(-0.5), Vec3::splat(0.5)));
        let target = (min + max) * 0.5;
        let radius = (max - min).length().max(0.05) * 0.5;
        let distance = (radius / (22.5f32.to_radians()).tan()).max(0.25) * 1.35;
        Self {
            // sit on −Z, look along +Z (forward)
            yaw: PI,
            pitch: 0.35,
            distance,
            target,
        }
    }

    fn eye(&self) -> Vec3 {
        let pitch = self.pitch.clamp(-1.55, 1.55);
        self.target
            + Vec3::new(
                self.distance * self.yaw.sin() * pitch.cos(),
                self.distance * pitch.sin(),
                self.distance * self.yaw.cos() * pitch.cos(),
            )
    }

    fn apply(&self, scene: &mut RenderScene) {
        let eye = self.eye();
        let fov_y = scene.camera.fov_y;
        let far = (self.distance * 20.0).max(50.0);
        let near_max = (self.distance * 0.05).max(0.01);
        let near = scene.camera.near.clamp(0.01, near_max);
        scene.camera = Camera::look_at(eye, self.target);
        scene.camera.fov_y = fov_y;
        scene.camera.near = near;
        scene.camera.far = far;
    }

    fn add_orbit(&mut self, dx: f32, dy: f32) {
        const SENS: f32 = 0.005;
        self.yaw += dx * SENS;
        // DeviceEvent: +dy = mouse moved down. Drag down → look from below (pitch down).
        self.pitch = (self.pitch + dy * SENS).clamp(-1.55, 1.55);
    }

    fn add_pan(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        let forward = (self.target - eye).normalize_or_zero();
        let right = Vec3::Y.cross(forward).normalize_or_zero();
        let up = forward.cross(right).normalize_or_zero();
        let sens = self.distance * 0.0018;
        self.target += right * (-dx * sens) + up * (dy * sens);
    }

    fn add_zoom(&mut self, scroll_y: f32) {
        let factor = (1.0 - scroll_y * 0.0015).clamp(0.5, 1.5);
        self.distance = (self.distance * factor).clamp(0.05, 500.0);
    }
}

fn aabb(positions: &[[f32; 3]]) -> Option<(Vec3, Vec3)> {
    let mut it = positions.iter().copied();
    let first = it.next()?;
    let mut min = Vec3::from(first);
    let mut max = min;
    for p in it {
        let v = Vec3::from(p);
        min = min.min(v);
        max = max.max(v);
    }
    Some((min, max))
}

struct SceneTarget {
    _texture: wgpu::Texture,
    render_view: wgpu::TextureView,
    /// Kept so we can re-bind after image preview steals `PREVIEW_TEX_SLOT`.
    bind_view: wgpu::TextureView,
    size: (u32, u32),
}

impl SceneTarget {
    fn new(device: &wgpu::Device, w: u32, h: u32) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mesh preview"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let render_view = texture.create_view(&Default::default());
        let bind_view = texture.create_view(&Default::default());
        Self {
            _texture: texture,
            render_view,
            bind_view,
            size: (w, h),
        }
    }

    fn resize(&mut self, device: &wgpu::Device, w: u32, h: u32) {
        let w = w.max(1);
        let h = h.max(1);
        if self.size == (w, h) {
            return;
        }
        *self = Self::new(device, w, h);
    }

    /// Image preview owns the same slot; rebind every frame while mesh is active.
    fn bind(&self, device: &wgpu::Device, ui: &mut UiRenderer) {
        ui.bind_texture_view(device, PREVIEW_TEX_SLOT, self.bind_view.clone());
    }
}

/// GPU + CPU scene for the mesh preview (created lazily on the UI thread).
pub struct MeshPreviewGpu {
    visualizer: WgpuVisualizer,
    target: SceneTarget,
    scene: RenderScene,
    cam: OrbitCam,
    grid_half: f32,
    grid_step: f32,
    orbiting: bool,
    panning: bool,
    viewport: Vec2,
    mesh_epoch: u64,
}

impl MeshPreviewGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut UiRenderer) -> Self {
        let mut visualizer = WgpuVisualizer::new(device, queue);
        visualizer.set_debug_view(DebugView::Wireframe);
        let target = SceneTarget::new(device, 1, 1);
        target.bind(device, renderer);
        visualizer.ensure_target(1, 1);
        Self {
            visualizer,
            target,
            scene: RenderScene::new(),
            cam: OrbitCam::fit(&[]),
            grid_half: 2.5,
            grid_step: 0.25,
            orbiting: false,
            panning: false,
            viewport: Vec2::ONE,
            mesh_epoch: 1,
        }
    }

    pub fn load_mesh(&mut self, mut mesh: Mesh) {
        let cam = OrbitCam::fit(&mesh.positions);
        // World-fixed grid like model-rig (`debug.grid(Vec3::ZERO, …)`). Size follows the mesh.
        let radius = cam.distance * 0.45;
        self.grid_half = radius.max(0.5) * 3.0;
        self.grid_step = (self.grid_half / 10.0).max(0.01);
        self.cam = cam;
        self.orbiting = false;
        self.panning = false;

        // Store handles restart at (0, 0). Visualizer keys GPU meshes by handle+version,
        // so two decoded blobs both at version 1 would skip the upload.
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1);
        mesh.version = self.mesh_epoch;

        let mut scene = RenderScene::new();
        scene.lights.clear();
        let h_mesh = scene.meshes.insert(mesh);
        let h_mat = scene.materials.insert(Material::new([0.55, 0.55, 0.58, 1.0], 0.0, 0.8));
        scene.nodes.insert(Node {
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
        self.viewport = size;
    }

    pub fn navigate(&mut self, hovered: bool, rect: Rect, input: &FrameInput) {
        // model-rig: RMB orbit, MMB pan; flags stick until button up (even if cursor leaves).
        if input.mouse_right_pressed {
            self.orbiting = hovered;
        }
        if !input.mouse_right_down {
            self.orbiting = false;
        }
        if input.mouse_middle_pressed {
            self.panning = hovered;
        }
        if !input.mouse_middle_down {
            self.panning = false;
        }

        if self.orbiting {
            self.cam.add_orbit(input.look_delta.x, input.look_delta.y);
        }
        if self.panning {
            self.cam.add_pan(input.look_delta.x, input.look_delta.y);
        }

        if rect.contains(input.mouse_pos) && input.scroll_delta.y.abs() > 0.0 {
            self.cam.add_zoom(input.scroll_delta.y);
        }
    }

    pub fn interacting(&self) -> bool {
        self.orbiting || self.panning
    }

    pub fn render(&mut self, device: &wgpu::Device, renderer: &mut UiRenderer) {
        let w = self.viewport.x.round().max(1.0) as u32;
        let h = self.viewport.y.round().max(1.0) as u32;
        self.target.resize(device, w, h);
        self.target.bind(device, renderer);
        self.visualizer.ensure_target(w, h);
        self.visualizer.set_debug_view(DebugView::Wireframe);

        self.cam.apply(&mut self.scene);
        let dbg = &mut self.scene.debug;
        dbg.clear();
        dbg.grid(
            Vec3::ZERO,
            self.grid_half,
            self.grid_step,
            [0.22, 0.22, 0.24, 0.10],
            4,
            [0.28, 0.28, 0.30, 0.28],
        );
        dbg.axes(Vec3::ZERO, (self.grid_half * 0.25).max(self.grid_step * 2.0));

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
            gpu.orbiting = false;
            gpu.panning = false;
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

    #[test]
    fn default_orbit_looks_along_z_plus() {
        let cam = OrbitCam {
            yaw: PI,
            pitch: 0.0,
            distance: 8.0,
            target: Vec3::ZERO,
        };
        let c = {
            let mut scene = RenderScene::new();
            cam.apply(&mut scene);
            scene.camera
        };
        let dir = (c.target - c.eye).normalize();
        assert!(dir.z > 0.99, "look dir {dir:?} should be +Z");
        assert!(dir.x.abs() < 0.01);
        assert!(dir.y.abs() < 0.01);
        assert!(c.eye.z < 0.0, "eye should sit on −Z looking toward +Z");
    }

    #[test]
    fn orbit_mouse_down_raises_camera() {
        let mut cam = OrbitCam {
            yaw: PI,
            pitch: 0.0,
            distance: 8.0,
            target: Vec3::ZERO,
        };
        let y0 = cam.eye().y;
        cam.add_orbit(0.0, 20.0);
        assert!(
            cam.eye().y > y0,
            "mouse-down should raise the eye so the view looks down"
        );
    }

    #[test]
    fn pan_follows_view_xy() {
        let mut cam = OrbitCam {
            yaw: PI,
            pitch: 0.0,
            distance: 8.0,
            target: Vec3::ZERO,
        };
        cam.add_pan(100.0, 0.0);
        assert!(
            cam.target.x < -0.1,
            "mouse-right: camera trucks −X so the image follows, got {}",
            cam.target.x
        );
        assert!(cam.target.y.abs() < 0.05);
        cam.target = Vec3::ZERO;
        cam.add_pan(0.0, 100.0);
        assert!(
            cam.target.y > 0.1,
            "mouse-down: camera trucks +Y so the image follows, got {}",
            cam.target.y
        );
        assert!(cam.target.x.abs() < 0.05);
        assert!(cam.target.z.abs() < 0.05);
    }
}
