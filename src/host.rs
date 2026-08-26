//! Winit + wgpu host for the file viewer (adapted from mega-ui examples).

use std::sync::Arc;
use std::time::Instant;

use glam::Vec2;
use mega_ui::wgpu::UiRenderer;
use mega_ui::{CursorIcon, Ui, UiInput};

pub use mega_ui::wgpu::DrawStats;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Icon, Window as WinitWindow, WindowId};
use mega_render::WGPU_FEATURES;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: UiRenderer,
}

#[derive(Default, Clone)]
pub struct FrameInput {
    pub mouse_pos: Vec2,
    pub mouse_down: bool,
    pub mouse_pressed: bool,
    pub mouse_released: bool,
    pub mouse_right_down: bool,
    pub mouse_right_pressed: bool,
    pub mouse_right_released: bool,
    pub mouse_middle_down: bool,
    pub mouse_middle_pressed: bool,
    pub mouse_middle_released: bool,
    /// Raw device mouse motion this frame (same as model-rig / model-painter).
    pub look_delta: Vec2,
    pub scroll_delta: Vec2,
    text: String,
    key_backspace: bool,
    key_delete: bool,
    key_enter: bool,
    key_left: bool,
    key_right: bool,
    key_up: bool,
    key_down: bool,
    key_home: bool,
    pub key_end: bool,
    pub key_shift: bool,
    key_ctrl: bool,
    key_copy: bool,
    key_paste: bool,
    key_cut: bool,
    key_select_all: bool,
    key_duplicate: bool,
    modifiers: winit::keyboard::ModifiersState,
    /// System/internal clipboard text for this frame's paste.
    clipboard_paste: String,
}

impl FrameInput {
    fn clear_edges(&mut self) {
        self.mouse_pressed = false;
        self.mouse_released = false;
        self.mouse_right_pressed = false;
        self.mouse_right_released = false;
        self.mouse_middle_pressed = false;
        self.mouse_middle_released = false;
        self.look_delta = Vec2::ZERO;
        self.scroll_delta = Vec2::ZERO;
        self.text.clear();
        self.key_backspace = false;
        self.key_delete = false;
        self.key_enter = false;
        self.key_left = false;
        self.key_right = false;
        self.key_up = false;
        self.key_down = false;
        self.key_home = false;
        self.key_end = false;
        self.key_copy = false;
        self.key_paste = false;
        self.key_cut = false;
        self.key_select_all = false;
        self.key_duplicate = false;
        self.clipboard_paste.clear();
    }

    fn shortcut_mod(&self) -> bool {
        self.modifiers.control_key() || self.modifiers.super_key()
    }

    pub fn to_ui(&self, viewport: Vec2, dt: f32) -> UiInput {
        UiInput {
            mouse_pos: self.mouse_pos,
            mouse_down: self.mouse_down,
            mouse_pressed: self.mouse_pressed,
            mouse_released: self.mouse_released,
            mouse_right_down: self.mouse_right_down,
            mouse_right_pressed: self.mouse_right_pressed,
            mouse_right_released: self.mouse_right_released,
            mouse_middle_down: self.mouse_middle_down,
            mouse_middle_pressed: self.mouse_middle_pressed,
            mouse_middle_released: self.mouse_middle_released,
            viewport,
            scroll_delta: self.scroll_delta,
            dt,
            text: self.text.clone(),
            key_backspace: self.key_backspace,
            key_delete: self.key_delete,
            key_enter: self.key_enter,
            key_left: self.key_left,
            key_right: self.key_right,
            key_up: self.key_up,
            key_down: self.key_down,
            key_home: self.key_home,
            key_end: self.key_end,
            key_shift: self.key_shift,
            // Treat Cmd (macOS) like Ctrl so widgets suppress character insert on shortcuts.
            key_ctrl: self.key_ctrl || self.modifiers.super_key(),
            key_copy: self.key_copy,
            key_paste: self.key_paste,
            key_cut: self.key_cut,
            key_select_all: self.key_select_all,
            key_duplicate: self.key_duplicate,
            clipboard: self.clipboard_paste.clone(),
        }
    }
}

/// App scene driven by the host event loop.
pub trait Scene {
    fn title() -> &'static str;
    fn window_size() -> (f64, f64) {
        (1100.0, 720.0)
    }
    fn init(_ui: &mut Ui) {}
    /// Build widgets for this frame. Return `true` to keep redrawing.
    fn build(ui: &mut Ui, state: &mut Self, viewport: Vec2, dt: f32, stats: DrawStats) -> bool;
    fn begin_frame(_state: &mut Self, _input: &FrameInput) {}
    /// Upload dynamic textures (preview image, etc.) before draw.
    fn sync_gpu(
        _state: &mut Self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _renderer: &mut UiRenderer,
    ) {
    }
    /// Offscreen 3D (or other) pass after UI layout, before UI draw.
    fn render_scene(
        _state: &mut Self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        _renderer: &mut UiRenderer,
    ) {
    }
    fn want_quit(state: &Self) -> bool {
        let _ = state;
        false
    }
}

pub struct Host<S: Scene> {
    window: Option<Arc<WinitWindow>>,
    gpu: Option<Gpu>,
    ui: Ui,
    state: S,
    input: FrameInput,
    last_frame: Instant,
    cursor: CursorIcon,
    draw_stats: DrawStats,
    clipboard: Option<arboard::Clipboard>,
}

impl<S: Scene> Host<S> {
    pub fn new(state: S) -> Self {
        let mut ui = Ui::new();
        S::init(&mut ui);
        Self {
            window: None,
            gpu: None,
            ui,
            state,
            input: FrameInput::default(),
            last_frame: Instant::now(),
            cursor: CursorIcon::Default,
            draw_stats: DrawStats::default(),
            clipboard: arboard::Clipboard::new().ok(),
        }
    }

    pub fn run(state: S) {
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
        let event_loop = EventLoop::new().expect("event loop");
        event_loop.set_control_flow(ControlFlow::Wait);
        let mut host = Self::new(state);
        event_loop.run_app(&mut host).expect("run app");
    }

    fn init_gpu(&mut self, window: Arc<WinitWindow>) {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(window.clone())
            .expect("create surface");

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("no suitable GPU adapter");

        let mut limits = wgpu::Limits::default();
        let adapter_bytes = adapter.limits().max_color_attachment_bytes_per_sample;
        limits.max_color_attachment_bytes_per_sample = adapter_bytes.min(64).max(36);

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("mega-ui demo"),
            required_features: adapter.features() & WGPU_FEATURES,
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .expect("request_device");

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let renderer = UiRenderer::new(&device, &queue, format, &self.ui);
        renderer.set_viewport(&queue, width as f32, height as f32);

        self.gpu = Some(Gpu {
            device,
            queue,
            surface,
            config,
            renderer,
        });
        self.window = Some(window);
    }

    fn resize(&mut self, width: u32, height: u32) {
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        if width == 0 || height == 0 {
            return;
        }
        gpu.config.width = width;
        gpu.config.height = height;
        gpu.surface.configure(&gpu.device, &gpu.config);
        gpu.renderer
            .set_viewport(&gpu.queue, width as f32, height as f32);
    }

    fn redraw(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }

        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;

        let viewport = Vec2::new(size.width as f32, size.height as f32);
        S::begin_frame(&mut self.state, &self.input);
        let input = self.input.to_ui(viewport, dt);
        self.ui.begin_frame(input);
        let keep = S::build(
            &mut self.ui,
            &mut self.state,
            viewport,
            dt,
            self.draw_stats,
        );
        let out = self.ui.end_frame();
        let needs_repaint = out.needs_repaint || keep;

        if let Some(text) = out.clipboard {
            if let Some(cb) = self.clipboard.as_mut() {
                let _ = cb.set_text(text);
            }
        }

        self.apply_cursor(&window, out.cursor);

        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };

        S::sync_gpu(
            &mut self.state,
            &gpu.device,
            &gpu.queue,
            &mut gpu.renderer,
        );
        S::render_scene(
            &mut self.state,
            &gpu.device,
            &gpu.queue,
            &mut gpu.renderer,
        );
        gpu.renderer
            .sync_atlases(&gpu.device, &gpu.queue, &mut self.ui);

        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                gpu.surface.configure(&gpu.device, &gpu.config);
                window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => {
                window.request_redraw();
                return;
            }
        };

        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("ui frame"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ui pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.04,
                            g: 0.04,
                            b: 0.04,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.draw_stats = gpu.renderer.draw(&gpu.queue, &mut pass, &out.draw_list);
        }

        gpu.queue.submit(Some(encoder.finish()));
        gpu.queue.present(frame);
        self.input.clear_edges();

        if needs_repaint {
            window.request_redraw();
        }
    }

    fn begin_paste(&mut self) {
        self.input.key_paste = true;
        if !self.input.clipboard_paste.is_empty() {
            return;
        }
        if let Some(cb) = self.clipboard.as_mut() {
            if let Ok(text) = cb.get_text() {
                self.input.clipboard_paste = text;
            }
        }
    }

    fn apply_cursor(&mut self, window: &WinitWindow, cursor: CursorIcon) {
        if cursor == self.cursor {
            return;
        }
        self.cursor = cursor;
        window.set_cursor(map_cursor(cursor));
    }
}

impl<S: Scene> ApplicationHandler for Host<S> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (w, h) = S::window_size();
        let mut attrs = WinitWindow::default_attributes()
            .with_title(S::title())
            .with_inner_size(LogicalSize::new(w, h))
            // Avoid registering a taskbar button before icons are applied.
            .with_visible(false);
        #[cfg(windows)]
        {
            use winit::dpi::PhysicalSize;
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};

            // Prefer the icon embedded by winresource (ordinal 1).
            let small = Icon::from_resource(1, Some(PhysicalSize::new(32, 32)))
                .ok()
                .or_else(|| load_window_icon(32));
            let big = Icon::from_resource(1, Some(PhysicalSize::new(256, 256)))
                .ok()
                .or_else(|| Icon::from_resource(1, Some(PhysicalSize::new(48, 48))).ok())
                .or_else(|| load_window_icon(256));
            if let Some(icon) = small.clone() {
                attrs = attrs.with_window_icon(Some(icon));
            }
            if let Some(icon) = big.clone() {
                attrs = attrs.with_taskbar_icon(Some(icon));
            }

            let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
            {
                use winit::platform::windows::WindowExtWindows;
                use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(handle) = window.as_ref().window_handle() {
                    if let RawWindowHandle::Win32(h) = handle.as_raw() {
                        crate::win_assoc::apply_hwnd_icons(h.hwnd.get() as _);
                    }
                }
                // Re-apply via winit APIs after HWND exists.
                if let Some(icon) = big {
                    window.set_taskbar_icon(Some(icon));
                }
                if let Some(icon) = small {
                    window.set_window_icon(Some(icon));
                }
            }
            window.set_visible(true);
            self.init_gpu(window.clone());
            window.request_redraw();
            return;
        }
        #[cfg(not(windows))]
        {
            if let Some(icon) = load_window_icon(32) {
                attrs = attrs.with_window_icon(Some(icon));
            }
            let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
            window.set_visible(true);
            self.init_gpu(window.clone());
            window.request_redraw();
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.input.look_delta += Vec2::new(delta.0 as f32, delta.1 as f32);
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.resize(size.width, size.height);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = self.window.as_ref().map(|w| w.inner_size());
                if let Some(size) = size {
                    self.resize(size.width, size.height);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                if S::want_quit(&self.state) {
                    event_loop.exit();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.input.mouse_pos = Vec2::new(position.x as f32, position.y as f32);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        if down && !self.input.mouse_down {
                            self.input.mouse_pressed = true;
                        }
                        if !down && self.input.mouse_down {
                            self.input.mouse_released = true;
                        }
                        self.input.mouse_down = down;
                    }
                    MouseButton::Right => {
                        if down && !self.input.mouse_right_down {
                            self.input.mouse_right_pressed = true;
                        }
                        if !down && self.input.mouse_right_down {
                            self.input.mouse_right_released = true;
                        }
                        self.input.mouse_right_down = down;
                    }
                    MouseButton::Middle => {
                        if down && !self.input.mouse_middle_down {
                            self.input.mouse_middle_pressed = true;
                        }
                        if !down && self.input.mouse_middle_down {
                            self.input.mouse_middle_released = true;
                        }
                        self.input.mouse_middle_down = down;
                    }
                    _ => {}
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.input.scroll_delta = match delta {
                    MouseScrollDelta::LineDelta(x, y) => Vec2::new(x * 40.0, y * 40.0),
                    MouseScrollDelta::PixelDelta(p) => Vec2::new(p.x as f32, p.y as f32),
                };
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.input.modifiers = mods.state();
                self.input.key_shift = mods.state().shift_key();
                self.input.key_ctrl = mods.state().control_key();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed {
                    return;
                }
                let shortcut = self.input.shortcut_mod();
                match &event.logical_key {
                    Key::Named(NamedKey::Backspace) => self.input.key_backspace = true,
                    Key::Named(NamedKey::Delete) => self.input.key_delete = true,
                    Key::Named(NamedKey::Enter) => self.input.key_enter = true,
                    Key::Named(NamedKey::ArrowLeft) => self.input.key_left = true,
                    Key::Named(NamedKey::ArrowRight) => self.input.key_right = true,
                    Key::Named(NamedKey::ArrowUp) => self.input.key_up = true,
                    Key::Named(NamedKey::ArrowDown) => self.input.key_down = true,
                    Key::Named(NamedKey::Home) => self.input.key_home = true,
                    Key::Named(NamedKey::End) => self.input.key_end = true,
                    Key::Character(c) if shortcut => match c.to_lowercase().as_str() {
                        "c" => self.input.key_copy = true,
                        "v" => self.begin_paste(),
                        "x" => self.input.key_cut = true,
                        "a" => self.input.key_select_all = true,
                        "d" => self.input.key_duplicate = true,
                        _ => {}
                    },
                    _ => {}
                }
                // Physical keys: more reliable with Ctrl/Cmd across platforms.
                if shortcut {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        match code {
                            KeyCode::KeyC => self.input.key_copy = true,
                            KeyCode::KeyV => self.begin_paste(),
                            KeyCode::KeyX => self.input.key_cut = true,
                            KeyCode::KeyA => self.input.key_select_all = true,
                            KeyCode::KeyD => self.input.key_duplicate = true,
                            _ => {}
                        }
                    }
                }
                if !shortcut {
                    if let Some(text) = event.text.as_ref() {
                        for ch in text.chars() {
                            if !ch.is_control() {
                                self.input.text.push(ch);
                            }
                        }
                    }
                }
                if let PhysicalKey::Code(KeyCode::Escape) = event.physical_key {
                    event_loop.exit();
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                self.input.text.push_str(&text);
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn map_cursor(icon: CursorIcon) -> winit::window::CursorIcon {
    match icon {
        CursorIcon::Default => winit::window::CursorIcon::Default,
        CursorIcon::Pointer => winit::window::CursorIcon::Pointer,
        CursorIcon::Move => winit::window::CursorIcon::Move,
        CursorIcon::ResizeNwse => winit::window::CursorIcon::NwseResize,
        CursorIcon::ResizeEw => winit::window::CursorIcon::EwResize,
        CursorIcon::ResizeNs => winit::window::CursorIcon::NsResize,
        CursorIcon::Text => winit::window::CursorIcon::Text,
    }
}

fn load_window_icon(max_edge: u32) -> Option<Icon> {
    let bytes = include_bytes!("../assets/icon.ico");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let img = if img.width() > max_edge || img.height() > max_edge {
        image::imageops::resize(&img, max_edge, max_edge, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

