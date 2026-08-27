//! Shared orbit camera + offscreen target for 3D previews (mesh / skin).

use std::f32::consts::PI;

use glam::{Vec2, Vec3};
use mega_render::{Camera, Scene as RenderScene};
use mega_ui::wgpu::UiRenderer;
use mega_ui::Rect;

use crate::host::FrameInput;
use crate::preview::PREVIEW_TEX_SLOT;

/// Copied from `model-rig` `framework.rs` (`OrbitCam`). Camera only — content stays in world space.
#[derive(Clone, Copy)]
pub struct OrbitCam {
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
}

impl OrbitCam {
    pub fn fit(positions: &[[f32; 3]]) -> Self {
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

    pub fn eye(&self) -> Vec3 {
        let pitch = self.pitch.clamp(-1.55, 1.55);
        self.target
            + Vec3::new(
                self.distance * self.yaw.sin() * pitch.cos(),
                self.distance * pitch.sin(),
                self.distance * self.yaw.cos() * pitch.cos(),
            )
    }

    pub fn apply(&self, scene: &mut RenderScene) {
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

    pub fn add_orbit(&mut self, dx: f32, dy: f32) {
        const SENS: f32 = 0.005;
        self.yaw += dx * SENS;
        // DeviceEvent: +dy = mouse moved down. Drag down → look from below (pitch down).
        self.pitch = (self.pitch + dy * SENS).clamp(-1.55, 1.55);
    }

    pub fn add_pan(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        let forward = (self.target - eye).normalize_or_zero();
        let right = Vec3::Y.cross(forward).normalize_or_zero();
        let up = forward.cross(right).normalize_or_zero();
        let sens = self.distance * 0.0018;
        self.target += right * (-dx * sens) + up * (dy * sens);
    }

    pub fn add_zoom(&mut self, scroll_y: f32) {
        let factor = (1.0 - scroll_y * 0.0015).clamp(0.5, 1.5);
        self.distance = (self.distance * factor).clamp(0.05, 500.0);
    }

    pub fn distance(&self) -> f32 {
        self.distance
    }
}

pub fn aabb(positions: &[[f32; 3]]) -> Option<(Vec3, Vec3)> {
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

pub struct SceneTarget {
    _texture: wgpu::Texture,
    pub render_view: wgpu::TextureView,
    /// Kept so we can re-bind after image preview steals `PREVIEW_TEX_SLOT`.
    bind_view: wgpu::TextureView,
    size: (u32, u32),
}

impl SceneTarget {
    pub fn new(device: &wgpu::Device, w: u32, h: u32, label: &str) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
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

    pub fn resize(&mut self, device: &wgpu::Device, w: u32, h: u32, label: &str) {
        let w = w.max(1);
        let h = h.max(1);
        if self.size == (w, h) {
            return;
        }
        *self = Self::new(device, w, h, label);
    }

    /// Image preview owns the same slot; rebind every frame while 3D preview is active.
    pub fn bind(&self, device: &wgpu::Device, ui: &mut UiRenderer) {
        ui.bind_texture_view(device, PREVIEW_TEX_SLOT, self.bind_view.clone());
    }
}

pub struct NavState {
    pub orbiting: bool,
    pub panning: bool,
    pub viewport: Vec2,
}

impl NavState {
    pub fn new() -> Self {
        Self {
            orbiting: false,
            panning: false,
            viewport: Vec2::ONE,
        }
    }

    pub fn navigate(&mut self, cam: &mut OrbitCam, hovered: bool, rect: Rect, input: &FrameInput) {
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
            cam.add_orbit(input.look_delta.x, input.look_delta.y);
        }
        if self.panning {
            cam.add_pan(input.look_delta.x, input.look_delta.y);
        }

        if rect.contains(input.mouse_pos) && input.scroll_delta.y.abs() > 0.0 {
            cam.add_zoom(input.scroll_delta.y);
        }
    }

    pub fn interacting(&self) -> bool {
        self.orbiting || self.panning
    }

    pub fn reset_drag(&mut self) {
        self.orbiting = false;
        self.panning = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
