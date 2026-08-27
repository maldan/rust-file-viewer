//! `mega-render/skin` blob → stick skeleton via `Scene::debug_skeleton`.

use glam::{Vec2, Vec3};
use mega_render::{
    Handle, Scene as RenderScene, SkeletonDebugOpts, Skin, SkinFile, Visualizer, WgpuVisualizer,
};
use mega_ui::wgpu::UiRenderer;
use mega_ui::Rect;

use crate::host::FrameInput;
use crate::preview::orbit_view::{NavState, OrbitCam, SceneTarget};

pub fn looks_like_skin_kind(kind: &str) -> bool {
    let k = kind.trim().to_ascii_lowercase();
    k == "mega-render/skin"
        || k == "application/x-mega-skin"
        || k == "skin"
        || k.ends_with("/skin")
}

pub fn sniff_skin(data: &[u8]) -> bool {
    data.len() >= 4 && data.starts_with(b"SKIN")
}

pub fn decode_skin(data: &[u8]) -> Result<SkinFile, String> {
    SkinFile::from_bytes(data).map_err(|e| e.to_string())
}

/// GPU + CPU scene for the skin preview (created lazily on the UI thread).
pub struct SkinPreviewGpu {
    visualizer: WgpuVisualizer,
    target: SceneTarget,
    scene: RenderScene,
    skin: Option<Handle<Skin>>,
    cam: OrbitCam,
    grid_half: f32,
    grid_step: f32,
    nav: NavState,
}

impl SkinPreviewGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut UiRenderer) -> Self {
        let mut visualizer =
            WgpuVisualizer::new(device, queue, wgpu::TextureFormat::Rgba8UnormSrgb);
        let target = SceneTarget::new(device, 1, 1, "skin preview");
        target.bind(device, renderer);
        visualizer.ensure_target(1, 1);
        Self {
            visualizer,
            target,
            scene: RenderScene::new(),
            skin: None,
            cam: OrbitCam::fit(&[]),
            grid_half: 2.5,
            grid_step: 0.25,
            nav: NavState::new(),
        }
    }

    pub fn load_skin(&mut self, file: SkinFile) {
        let mut scene = RenderScene::new();
        scene.lights.clear();
        let skin = file.into_skin(&mut scene.nodes);
        let positions: Vec<[f32; 3]> = skin
            .joints
            .iter()
            .map(|&j| {
                let p = scene.world_matrix(j).transform_point3(Vec3::ZERO);
                [p.x, p.y, p.z]
            })
            .collect();
        let h_skin = scene.skins.insert(skin);

        let cam = OrbitCam::fit(&positions);
        let radius = cam.distance() * 0.45;
        self.grid_half = radius.max(0.5) * 3.0;
        self.grid_step = (self.grid_half / 10.0).max(0.01);
        self.cam = cam;
        self.nav.reset_drag();
        self.cam.apply(&mut scene);
        self.visualizer.clear_scene_gpu_cache();
        self.scene = scene;
        self.skin = Some(h_skin);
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
        self.target.resize(device, w, h, "skin preview");
        self.target.bind(device, renderer);
        self.visualizer.ensure_target(w, h);

        self.cam.apply(&mut self.scene);
        self.scene.debug.clear();
        self.scene.debug.grid(
            Vec3::ZERO,
            self.grid_half,
            self.grid_step,
            [0.22, 0.22, 0.24, 0.10],
            4,
            [0.28, 0.28, 0.30, 0.28],
        );
        self.scene.debug.axes(
            Vec3::ZERO,
            (self.grid_half * 0.25).max(self.grid_step * 2.0),
        );
        if let Some(h) = self.skin {
            self.scene
                .debug_skeleton(h, &SkeletonDebugOpts::DEFAULT);
        }

        self.visualizer.sync(&self.scene);
        let aspect = w as f32 / h as f32;
        self.visualizer
            .render_to(&self.scene, aspect, &self.target.render_view);
    }
}

/// Owns the wgpu visualizer across selection changes (pipelines are expensive).
pub struct SkinPreview {
    gpu: Option<SkinPreviewGpu>,
    pending: Option<SkinFile>,
    viewport: Vec2,
}

impl SkinPreview {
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
            gpu.skin = None;
            gpu.nav.reset_drag();
        }
    }

    pub fn set_pending(&mut self, file: SkinFile) {
        self.pending = Some(file);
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
            self.gpu = Some(SkinPreviewGpu::new(device, queue, renderer));
        }
        let gpu = self.gpu.as_mut().unwrap();
        gpu.set_viewport(self.viewport);
        if let Some(file) = self.pending.take() {
            gpu.load_skin(file);
        }
        gpu.render(device, renderer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_matches_mega_render_skin() {
        assert!(looks_like_skin_kind("mega-render/skin"));
        assert!(looks_like_skin_kind("SKIN"));
        assert!(looks_like_skin_kind("application/x-mega-skin"));
        assert!(!looks_like_skin_kind("mega-render/mesh"));
    }

    #[test]
    fn sniff_magic() {
        assert!(sniff_skin(b"SKIN...."));
        assert!(!sniff_skin(b"MESH...."));
    }
}
