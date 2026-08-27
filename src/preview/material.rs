//! `mega-render/material` blob → lit sphere with resolved archive textures.

use glam::{Vec2, Vec3};
use mega_render::{
    sphere, Material, MaterialFile, MaterialFileMaps, MaterialMaps, Node, Scene as RenderScene,
    Texture, Transform, Visualizer, WgpuVisualizer,
};
use mega_ui::wgpu::UiRenderer;
use mega_ui::Rect;

use crate::archive::{join_dir, OpenedArchive};
use crate::host::FrameInput;
use crate::preview::image::decode_image;
use crate::preview::orbit_view::{NavState, OrbitCam, SceneTarget};

pub fn looks_like_material_kind(kind: &str) -> bool {
    let k = kind.trim().to_ascii_lowercase();
    k == "mega-render/material"
        || k == "application/x-mega-material"
        || k == "material"
        || k == "mat"
        || k.ends_with("/material")
        || k.ends_with("/mat")
}

pub fn sniff_material(data: &[u8]) -> bool {
    data.len() >= 4 && data.starts_with(b"MAT ")
}

pub fn decode_material(data: &[u8]) -> Result<MaterialFile, String> {
    MaterialFile::from_bytes(data).map_err(|e| e.to_string())
}

/// Decoded map pixels ready for `Texture` insert (id = archive path key).
#[derive(Clone)]
pub struct MaterialMapPixels {
    pub id: String,
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub srgb: bool,
}

/// Recipe + optional maps loaded from the archive.
pub struct MaterialPreviewData {
    pub file: MaterialFile,
    pub maps: Vec<MaterialMapPixels>,
    pub maps_found: usize,
    pub maps_wanted: usize,
}

/// Raw archive bytes for one texture id (srgb flag chosen by slot).
pub type MaterialTexRaw = (String, Vec<u8>, bool);

/// Pull texture bytes from the archive for every map slot that has an id.
pub fn collect_material_tex_raw(
    arch: &OpenedArchive,
    mat_path: &str,
    file: &MaterialFile,
) -> Vec<MaterialTexRaw> {
    let mat_dir = parent_dir(mat_path);
    let mut out = Vec::new();
    let mut push = |id: &str, srgb: bool| {
        if id.is_empty() || out.iter().any(|(i, _, _)| i == id) {
            return;
        }
        if let Some(data) = read_tex_bytes(arch, id, &mat_dir) {
            out.push((id.to_string(), data, srgb));
        }
    };

    match &file.maps {
        MaterialFileMaps::Single {
            albedo,
            normal,
            metallic_roughness,
        } => {
            if let Some(id) = albedo {
                push(id, true);
            }
            if let Some(id) = normal {
                push(id, false);
            }
            if let Some(id) = metallic_roughness {
                push(id, false);
            }
        }
        MaterialFileMaps::Udim {
            albedo,
            normal,
            metallic_roughness,
        } => {
            for (_, id) in albedo {
                push(id, true);
            }
            for (_, id) in normal {
                push(id, false);
            }
            for (_, id) in metallic_roughness {
                push(id, false);
            }
        }
    }
    out
}

fn parent_dir(path: &str) -> String {
    let path = path.trim_end_matches('/');
    match path.rfind('/') {
        Some(0) | None => "/".into(),
        Some(i) => path[..i].into(),
    }
}

fn read_tex_bytes(arch: &OpenedArchive, id: &str, mat_dir: &str) -> Option<Vec<u8>> {
    let trimmed = id.trim_start_matches('/');
    let candidates = [
        id.to_string(),
        trimmed.to_string(),
        format!("/{trimmed}"),
        join_dir(mat_dir, trimmed),
        join_dir(mat_dir, id),
    ];
    let mut tried = Vec::new();
    for p in candidates {
        if tried.iter().any(|t| t == &p) {
            continue;
        }
        tried.push(p.clone());
        if let Ok(data) = arch.read_all(&p) {
            return Some(data);
        }
    }
    None
}

pub fn build_material_ready(bytes: &[u8], tex_raw: Vec<MaterialTexRaw>) -> Result<MaterialPreviewData, String> {
    let file = decode_material(bytes)?;
    let maps_wanted = file.texture_ids().len();
    let mut maps = Vec::new();
    for (id, data, srgb) in tex_raw {
        match decode_image(&data) {
            Ok(img) => maps.push(MaterialMapPixels {
                id,
                pixels: img.pixels,
                width: img.width,
                height: img.height,
                srgb,
            }),
            Err(_) => {}
        }
    }
    let maps_found = maps.len();
    Ok(MaterialPreviewData {
        file,
        maps,
        maps_found,
        maps_wanted,
    })
}

fn ids_match(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let a = a.trim_start_matches('/');
    let b = b.trim_start_matches('/');
    a == b
}

fn find_map<'a>(maps: &'a [MaterialMapPixels], id: &str) -> Option<&'a MaterialMapPixels> {
    maps.iter().find(|m| ids_match(&m.id, id))
}

fn material_from_file(
    file: MaterialFile,
    textures: &mut mega_render::TextureStore,
    maps: &[MaterialMapPixels],
) -> Material {
    let mut intern = |id: &Option<String>| -> Option<mega_render::Handle<Texture>> {
        let id = id.as_ref()?;
        if let Some(h) = textures.get_by_id(id) {
            return Some(h);
        }
        let pixels = find_map(maps, id)?;
        let tex = Texture {
            id: id.clone(),
            width: pixels.width,
            height: pixels.height,
            rgba: pixels.pixels.clone(),
            version: 1,
            srgb: pixels.srgb,
            dirty: None,
            gpu_resident: false,
        };
        Some(textures.insert(tex))
    };

    let maps = match file.maps {
        MaterialFileMaps::Single {
            albedo,
            normal,
            metallic_roughness,
        } => MaterialMaps::Single {
            albedo: intern(&albedo),
            normal: intern(&normal),
            metallic_roughness: intern(&metallic_roughness),
        },
        MaterialFileMaps::Udim {
            albedo,
            normal,
            metallic_roughness,
        } => MaterialMaps::Udim {
            albedo: albedo
                .into_iter()
                .filter_map(|(u, id)| intern(&Some(id)).map(|h| (u, h)))
                .collect(),
            normal: normal
                .into_iter()
                .filter_map(|(u, id)| intern(&Some(id)).map(|h| (u, h)))
                .collect(),
            metallic_roughness: metallic_roughness
                .into_iter()
                .filter_map(|(u, id)| intern(&Some(id)).map(|h| (u, h)))
                .collect(),
        },
    };

    Material {
        albedo: file.albedo,
        metallic: file.metallic,
        roughness: file.roughness,
        sss_strength: file.sss_strength,
        sss_color: file.sss_color,
        sss_curvature: file.sss_curvature,
        maps,
        alpha_cutoff: file.alpha_cutoff,
        shading_model: file.shading_model,
    }
}

/// GPU + CPU scene for the material preview (created lazily on the UI thread).
pub struct MaterialPreviewGpu {
    visualizer: WgpuVisualizer,
    target: SceneTarget,
    scene: RenderScene,
    cam: OrbitCam,
    grid_half: f32,
    grid_step: f32,
    nav: NavState,
}

impl MaterialPreviewGpu {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut UiRenderer) -> Self {
        let mut visualizer =
            WgpuVisualizer::new(device, queue, wgpu::TextureFormat::Rgba8UnormSrgb);
        let target = SceneTarget::new(device, 1, 1, "material preview");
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
        }
    }

    pub fn load_material(&mut self, data: MaterialPreviewData) {
        let mut scene = RenderScene::new();
        // Keep default directional light for lit PBR sphere.
        scene.ambient = [0.12, 0.12, 0.14];

        let mat = material_from_file(data.file, &mut scene.textures, &data.maps);
        let h_mat = scene.materials.insert(mat);
        let mesh = sphere(0.5, 48, 32);
        let cam = OrbitCam::fit(&mesh.positions);
        let radius = cam.distance() * 0.45;
        self.grid_half = radius.max(0.5) * 3.0;
        self.grid_step = (self.grid_half / 10.0).max(0.01);
        self.cam = cam;
        self.nav.reset_drag();

        let h_mesh = scene.meshes.insert(mesh);
        scene.nodes.insert(Node {
            id: Node::new_id(),
            name: "preview_sphere".into(),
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
        self.target.resize(device, w, h, "material preview");
        self.target.bind(device, renderer);
        self.visualizer.ensure_target(w, h);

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
        dbg.axes(
            Vec3::ZERO,
            (self.grid_half * 0.25).max(self.grid_step * 2.0),
        );

        self.visualizer.sync(&self.scene);
        let aspect = w as f32 / h as f32;
        self.visualizer
            .render_to(&self.scene, aspect, &self.target.render_view);
    }
}

/// Owns the wgpu visualizer across selection changes (pipelines are expensive).
pub struct MaterialPreview {
    gpu: Option<MaterialPreviewGpu>,
    pending: Option<MaterialPreviewData>,
    viewport: Vec2,
}

impl MaterialPreview {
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

    pub fn set_pending(&mut self, data: MaterialPreviewData) {
        self.pending = Some(data);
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
            self.gpu = Some(MaterialPreviewGpu::new(device, queue, renderer));
        }
        let gpu = self.gpu.as_mut().unwrap();
        gpu.set_viewport(self.viewport);
        if let Some(data) = self.pending.take() {
            gpu.load_material(data);
        }
        gpu.render(device, renderer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_matches_mega_render_material() {
        assert!(looks_like_material_kind("mega-render/material"));
        assert!(looks_like_material_kind("MAT"));
        assert!(looks_like_material_kind("application/x-mega-material"));
        assert!(!looks_like_material_kind("mega-render/mesh"));
    }

    #[test]
    fn sniff_magic() {
        assert!(sniff_material(b"MAT ...."));
        assert!(!sniff_material(b"MESH...."));
    }
}
