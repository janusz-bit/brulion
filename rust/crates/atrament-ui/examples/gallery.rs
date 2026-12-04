//! The gallery in a window: winit (Wayland or X11, whichever the session has), wgpu on its
//! surface, atrament-ui's Window drawing every frame, clicks and Tab dispatched to it.
//! `cargo run -p atrament-ui --example gallery`.
//!
//! `--check` draws one frame, draws it again offscreen and with the CPU renderer, compares the
//! two (within 2 per channel) and exits — the headless check run under Xvfb or a headless
//! Wayland compositor (never on someone's screen).

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use atrament_base::{Point, Size, rgb};
use atrament_gpu::{GpuContext, GpuFrameBuilder, GpuRenderer, Offscreen};
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_scene::Atlas;
use atrament_text::FontCollection;
use atrament_ui::gallery::{GalleryState, gallery};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window as OsWindow, WindowId};

fn fonts() -> FontCollection {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/fonts");
    let mut fonts = FontCollection::new();
    for f in [
        "ui/BrulionInter-Regular.ttf",
        "ui/BrulionInter-Bold.ttf",
        "BrulionEmoji.ttf",
        "BrulionMath.otf",
    ] {
        fonts.add_font_file(dir.join(f));
    }
    fonts.set_fallback_families(&["Brulion Emoji", "Brulion Math"]);
    fonts
}

struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    context: GpuContext,
    renderer: GpuRenderer,
    builder: GpuFrameBuilder,
    paths: Atlas,
}

struct App {
    check: bool,
    os: Option<Arc<OsWindow>>,
    gpu: Option<Gpu>,
    ui: Option<atrament_ui::Window>,
    state: Rc<RefCell<GalleryState>>,
    cursor: Point,
    modifiers: ModifiersState,
    result: Option<Result<String, String>>,
}

impl App {
    fn redraw(&mut self) {
        let (Some(os), Some(gpu), Some(ui)) = (&self.os, &mut self.gpu, &mut self.ui) else {
            return;
        };
        let size = os.inner_size();
        let scale = os.scale_factor() as f32;
        ui.resize(
            Size {
                width: size.width as f32 / scale,
                height: size.height as f32 / scale,
            },
            scale,
        );
        if gpu.config.width != size.width.max(1) || gpu.config.height != size.height.max(1) {
            gpu.config.width = size.width.max(1);
            gpu.config.height = size.height.max(1);
            gpu.surface.configure(&gpu.context.device, &gpu.config);
        }
        ui.draw(gallery(&self.state));
        let (w, h) = ui.device_size();
        let frame = gpu.builder.build(ui.scene(), ui.atlas(), w, h);
        let paths = gpu.builder.path_atlas_mut();
        std::mem::swap(paths, &mut gpu.paths);
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => {
                // (Outdated, lost, occluded: configured again at the next frame.)
                gpu.config.width = 0;
                std::mem::swap(gpu.builder.path_atlas_mut(), &mut gpu.paths);
                return;
            }
        };
        let view = texture.texture.create_view(&Default::default());
        let clear = rgb(0xffffff);
        gpu.renderer
            .render(&frame, ui.atlas_mut(), &mut gpu.paths, &view, clear, 1.0);
        os.pre_present_notify();
        gpu.context.queue.present(texture);
        if self.check {
            // The same frame offscreen against the CPU renderer.
            let target = Offscreen::new(&gpu.context, w, h);
            let mut offscreen = GpuRenderer::new(&gpu.context, wgpu::TextureFormat::Rgba8Unorm);
            offscreen.render(
                &frame,
                ui.atlas_mut(),
                &mut gpu.paths,
                target.view(),
                clear,
                1.0,
            );
            let pixels = target.read(&gpu.context);
            let mut cpu = RasterTarget::new(w, h);
            RasterRenderer::new().render_target(ui.scene(), ui.atlas(), &mut cpu, clear, None);
            let largest = pixels
                .iter()
                .zip(&cpu.pixels)
                .flat_map(|(a, b)| {
                    [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)]
                        .map(|(x, y)| (x as i32 - y as i32).abs())
                })
                .max()
                .unwrap_or(0);
            let report = format!(
                "{w}×{h} at scale {scale} on {} ({:?}), surface {:?}: {} primitives, {} batches; GPU against CPU: largest difference {largest}",
                gpu.context.adapter.name,
                gpu.context.adapter.backend,
                gpu.config.format,
                ui.scene().len(),
                frame.batches.len()
            );
            self.result = Some(if largest <= 2 {
                Ok(report)
            } else {
                Err(report)
            });
        }
        std::mem::swap(gpu.builder.path_atlas_mut(), &mut gpu.paths);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.os.is_some() {
            return;
        }
        let attributes = OsWindow::default_attributes()
            .with_title("Atrament — galeria")
            .with_inner_size(winit::dpi::LogicalSize::new(480.0, 420.0));
        let os = Arc::new(event_loop.create_window(attributes).expect("a window"));
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let surface = instance.create_surface(os.clone()).expect("a surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("an adapter for the surface");
        let context = GpuContext::with_adapter(&adapter).expect("a device");
        let caps = surface.get_capabilities(&adapter);
        // The scene's colours are sRGB bytes already: a format that stores them as they are.
        let format = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        ]
        .into_iter()
        .find(|f| caps.formats.contains(f))
        .unwrap_or(caps.formats[0]);
        let size = os.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: Default::default(),
        };
        surface.configure(&context.device, &config);
        let renderer = GpuRenderer::new(&context, format);
        let scale = os.scale_factor() as f32;
        self.ui = Some(atrament_ui::Window::new(
            fonts(),
            Size {
                width: size.width as f32 / scale,
                height: size.height as f32 / scale,
            },
            scale,
        ));
        self.gpu = Some(Gpu {
            surface,
            config,
            context,
            renderer,
            builder: GpuFrameBuilder::new(),
            paths: Atlas::new(1024),
        });
        self.os = Some(os.clone());
        os.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(os) = &self.os {
                    os.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                if self.result.is_some() {
                    event_loop.exit();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.os.as_ref().map_or(1.0, |o| o.scale_factor());
                self.cursor = Point {
                    x: (position.x / scale) as f32,
                    y: (position.y / scale) as f32,
                };
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(ui) = &mut self.ui {
                    ui.click(self.cursor);
                }
                if let Some(os) = &self.os {
                    os.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let (Key::Named(NamedKey::Tab), Some(ui)) = (&event.logical_key, &mut self.ui) {
                    if self.modifiers.shift_key() {
                        ui.focus_previous();
                    } else {
                        ui.focus_next();
                    }
                }
                if let Some(os) = &self.os {
                    os.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn main() {
    let check = std::env::args().any(|a| a == "--check");
    let event_loop = EventLoop::new().expect("an event loop (a Wayland or X11 session)");
    let mut app = App {
        check,
        os: None,
        gpu: None,
        ui: None,
        state: Rc::new(RefCell::new(GalleryState::default())),
        cursor: Point::default(),
        modifiers: ModifiersState::default(),
        result: None,
    };
    event_loop.run_app(&mut app).expect("the event loop");
    match app.result {
        Some(Ok(report)) => println!("{report}"),
        Some(Err(report)) => {
            eprintln!("{report}");
            std::process::exit(1);
        }
        None => {}
    }
}
