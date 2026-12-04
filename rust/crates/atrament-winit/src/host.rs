//! The winit host: one `atrament_ui::App` on winit's event loop, each of its windows a winit
//! window drawn by wgpu, the platform's tasks and timers on the loop (`ControlFlow::WaitUntil`),
//! the input translated (keys.rs, ime.rs), AccessKit's adapter per window.
//!
//! ```ignore
//! atrament_winit::run(HostOptions::default(), fonts, |app| app.new_entity(|_| Gallery::default()).view())
//! ```

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

// (std's on native; the page's clock on the web, where std's Instant has none.)
use web_time::Instant;

use atrament_base::{Point, Size, WHITE, pt};
use atrament_gpu::{GpuContext, GpuFrameBuilder, GpuRenderer, Offscreen};
use atrament_raster::{RasterRenderer, RasterTarget};
use atrament_scene::{Atlas, Scene};
use atrament_text::FontCollection;
use atrament_ui::platform::{
    Appearance, CursorStyle, Decorations, ImageDecoder, Platform, PlatformWindow, ResizeEdge,
    TaskId, TitleBarButtons,
};
use atrament_ui::{
    AccessibilityEvent, AccessibilityTree, AnyView, App, MouseButton as AButton, MouseDownEvent,
    MouseExitEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, PlatformInput, PointerKind,
    ScrollWheelEvent, TouchPhase as ATouchPhase, WindowId as AWindowId,
};
use winit::application::ApplicationHandler;
use winit::event::{
    ElementState, MouseButton, MouseScrollDelta, StartCause, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, ResizeDirection, Window as OsWindow, WindowId};

use crate::clipboard::Clipboards;

/// AccessKit's adapter for a window: accesskit_winit's (AT-SPI, UIA, NSAccessibility, the web's
/// none), on Android AccessKit's own on AtramentActivity's view (accesskit_winit's needs
/// GameActivity's).
#[cfg(not(target_os = "android"))]
type A11yAdapter = accesskit_winit::Adapter;
#[cfg(target_os = "android")]
type A11yAdapter = accesskit_android::InjectingAdapter;

use crate::ime;
use crate::keys;

/// How the host runs.
#[derive(Clone, Debug)]
pub struct HostOptions {
    pub title: String,
    /// Logical px.
    pub size: Size,
    /// Draws one frame, draws it again offscreen and with the CPU renderer, compares them (within
    /// 2 per channel), and exits with the report: the headless check.
    pub check: bool,
    /// Keeps running this long, then exits (a test that reads the window from outside: AT-SPI).
    pub run_for: Option<Duration>,
    /// The check's report written here (the first frame's GPU against CPU) while the app keeps
    /// running: Android's, where nobody reads a phone's standard output.
    pub report_to: Option<std::path::PathBuf>,
    /// Who draws the window's frame: None asks the system (on Wayland, whether the compositor
    /// offers server-side decorations; elsewhere the system's).
    pub decorations: Option<Decorations>,
    /// Android: the activity the app runs in (android_main's argument).
    #[cfg(target_os = "android")]
    pub android_app: Option<winit::platform::android::activity::AndroidApp>,
}

impl Default for HostOptions {
    fn default() -> Self {
        HostOptions {
            title: "Atrament".into(),
            size: Size {
                width: 800.0,
                height: 600.0,
            },
            check: false,
            run_for: None,
            report_to: None,
            decorations: None,
            #[cfg(target_os = "android")]
            android_app: None,
        }
    }
}

/// The loop's own events: a task posted, AccessKit's requests, the desktop's settings read.
#[derive(Debug)]
pub enum UserEvent {
    Wake,
    AccessKit(accesskit_winit::Event),
    Desktop(Appearance, TitleBarButtons),
    /// A file picker's answer from its thread (the portal's): its request's id, the paths.
    Picked(u64, Vec<String>),
}

/// The desktop's look and title-bar layout (the portal's on Linux), shared by the windows.
#[derive(Clone, Debug, Default)]
struct DesktopSettings {
    appearance: Appearance,
    buttons: TitleBarButtons,
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        UserEvent::AccessKit(e)
    }
}

/// The platform on winit's loop: tasks and timers kept here, run by the host as they come due.
struct WinitPlatform {
    start: Instant,
    tasks: RefCell<VecDeque<TaskId>>,
    timers: RefCell<BTreeMap<(Instant, TaskId), ()>>,
    clipboards: Clipboards,
    proxy: EventLoopProxy<UserEvent>,
    /// AtramentActivity (none on a plain NativeActivity: the app's memory for a clipboard).
    #[cfg(target_os = "android")]
    android: Option<Rc<crate::android::Jni>>,
    /// The file pickers asked for, by their request's id.
    #[cfg_attr(
        not(any(freedesktop, target_os = "android", target_arch = "wasm32")),
        allow(dead_code)
    )]
    picks: RefCell<std::collections::HashMap<u64, atrament_ui::platform::Answer<Vec<String>>>>,
    #[cfg_attr(
        not(any(freedesktop, target_os = "android", target_arch = "wasm32")),
        allow(dead_code)
    )]
    next_pick: Cell<u64>,
    /// The page's event queue (the textarea's: a picker's answer joins it), once there is a page.
    #[cfg(target_arch = "wasm32")]
    web_push: RefCell<Option<crate::web::WebPush>>,
    /// Itself (an answer that comes later posts its task through it).
    #[cfg(target_arch = "wasm32")]
    me: RefCell<std::rc::Weak<WinitPlatform>>,
}

impl Platform for WinitPlatform {
    fn post(&self, id: TaskId) {
        self.tasks.borrow_mut().push_back(id);
        let _ = self.proxy.send_event(UserEvent::Wake);
    }
    fn post_delayed(&self, delay: Duration, id: TaskId) {
        self.timers
            .borrow_mut()
            .insert((Instant::now() + delay, id), ());
        let _ = self.proxy.send_event(UserEvent::Wake);
    }
    fn cancel(&self, id: TaskId) {
        self.tasks.borrow_mut().retain(|&t| t != id);
        self.timers.borrow_mut().retain(|&(_, t), _| t != id);
    }
    fn now(&self) -> Duration {
        self.start.elapsed()
    }
    fn write_clipboard(&self, text: &str) {
        #[cfg(target_os = "android")]
        if let Some(j) = &self.android {
            return j.write_clipboard(text);
        }
        self.clipboards.write(text, false);
    }
    fn read_clipboard(&self) -> Option<String> {
        #[cfg(target_os = "android")]
        if let Some(j) = &self.android {
            return j.read_clipboard();
        }
        self.clipboards.read(false)
    }
    fn write_primary_selection(&self, text: &str) {
        self.clipboards.write(text, true);
    }
    fn read_primary_selection(&self) -> Option<String> {
        self.clipboards.read(true)
    }
    fn open_url(&self, url: &str) -> bool {
        #[cfg(freedesktop)]
        return crate::desktop::open_url(url);
        #[cfg(windows)]
        return crate::windows::open_url(url);
        #[cfg(target_os = "android")]
        return self.android.as_ref().is_some_and(|j| j.open_url(url));
        #[cfg(not(any(freedesktop, windows, target_os = "android")))]
        {
            let _ = url;
            false
        }
    }
    #[cfg(target_os = "android")]
    fn share(&self, request: &atrament_ui::platform::ShareRequest) -> bool {
        self.android.as_ref().is_some_and(|j| {
            j.share(
                &request.title,
                &request.text,
                &request.mime_type,
                &request.files,
            )
        })
    }
    #[cfg(target_os = "android")]
    fn pick_files(
        &self,
        request: &atrament_ui::platform::FilePickRequest,
        answer: atrament_ui::platform::Answer<Vec<String>>,
    ) -> bool {
        use atrament_ui::platform::FilePickKind;
        let Some(j) = &self.android else {
            return false;
        };
        let id = self.next_pick.get();
        self.next_pick.set(id + 1);
        let kind = match request.kind {
            FilePickKind::OpenFile => 0,
            FilePickKind::OpenFiles => 1,
            FilePickKind::OpenFolder => 2,
            FilePickKind::SaveFile => 3,
        };
        if !j.pick_files(id, kind, &request.mime_types, &request.suggested_name) {
            return false;
        }
        self.picks.borrow_mut().insert(id, answer);
        true
    }
    /// The portal's FileChooser, on a thread of its own (the call lasts as long as the dialog).
    #[cfg(freedesktop)]
    fn pick_files(
        &self,
        request: &atrament_ui::platform::FilePickRequest,
        answer: atrament_ui::platform::Answer<Vec<String>>,
    ) -> bool {
        if !atrament_freedesktop::portal_available("") {
            return false;
        }
        let id = self.next_pick.get();
        self.next_pick.set(id + 1);
        let (request, proxy) = (request.clone(), self.proxy.clone());
        let token = format!("atrament{}_{id}", std::process::id());
        let spawned = std::thread::Builder::new()
            .name("atrament-file-chooser".into())
            .spawn(move || {
                let chosen = atrament_freedesktop::pick_files_portal("", "", &request, &token);
                let _ = proxy.send_event(UserEvent::Picked(id, chosen.unwrap_or_default()));
            });
        if spawned.is_err() {
            return false;
        }
        self.picks.borrow_mut().insert(id, answer);
        true
    }
    /// Windows' file dialog, on a thread of its own (modal: it runs its own message loop).
    #[cfg(windows)]
    fn pick_files(
        &self,
        request: &atrament_ui::platform::FilePickRequest,
        answer: atrament_ui::platform::Answer<Vec<String>>,
    ) -> bool {
        let id = self.next_pick.get();
        self.next_pick.set(id + 1);
        let (request, proxy) = (request.clone(), self.proxy.clone());
        let spawned = std::thread::Builder::new()
            .name("atrament-file-dialog".into())
            .spawn(move || {
                let chosen = crate::windows::pick_files(&request).unwrap_or_default();
                let _ = proxy.send_event(UserEvent::Picked(id, chosen));
            });
        if spawned.is_err() {
            return false;
        }
        self.picks.borrow_mut().insert(id, answer);
        true
    }
    #[cfg(windows)]
    fn double_click_interval(&self) -> Duration {
        crate::windows::double_click_interval()
    }
    fn image_decoder(&self) -> Option<Arc<dyn ImageDecoder>> {
        Some(Arc::new(atrament_image::Decoder))
    }
    /// The browser decodes (createImageBitmap: GIF, AVIF, BMP besides PNG, JPEG and WebP), the
    /// own decoder where it cannot.
    #[cfg(target_arch = "wasm32")]
    fn decodes_image_format(&self, format: &str) -> bool {
        matches!(
            format,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "avif" | "bmp" | "ico" | "svg"
        )
    }
    #[cfg(target_arch = "wasm32")]
    fn decode_image_async(
        &self,
        bytes: &[u8],
        max_side: i32,
        answer: atrament_ui::platform::Answer<Option<atrament_ui::platform::DecodedImage>>,
    ) {
        let bytes = bytes.to_vec();
        let me = self.me.borrow().clone();
        wasm_bindgen_futures::spawn_local(async move {
            let decoded = match crate::web::decode_image(&bytes, max_side).await {
                Some(d) => Some(d),
                None => atrament_image::Decoder.decode(&bytes, max_side),
            };
            if let Some(p) = me.upgrade() {
                answer.send(decoded, &*p);
            }
        });
    }
    #[cfg(target_arch = "wasm32")]
    fn pick_files(
        &self,
        request: &atrament_ui::platform::FilePickRequest,
        answer: atrament_ui::platform::Answer<Vec<String>>,
    ) -> bool {
        let Some(options) = crate::webinput::file_input_options(request) else {
            return false;
        };
        let Some(push) = self.web_push.borrow().clone() else {
            return false;
        };
        let id = self.next_pick.get();
        self.next_pick.set(id + 1);
        if !crate::web::pick_files(&options, id, push) {
            return false;
        }
        self.picks.borrow_mut().insert(id, answer);
        true
    }
}

struct Gpu {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    context: GpuContext,
    renderer: GpuRenderer,
    builder: GpuFrameBuilder,
    paths: Atlas,
}

/// The window drawn by the CPU renderer (atrament-raster, byte for byte the C++'s) and presented
/// through softbuffer: where no GPU adapter exists (a VM, a remote X session, a broken driver) or
/// when asked (`ATRAMENT_RENDERER=cpu`).
#[cfg(not(target_arch = "wasm32"))]
struct Cpu {
    surface: softbuffer::Surface<Arc<OsWindow>, Arc<OsWindow>>,
    raster: RasterRenderer,
    target: RasterTarget,
}

#[cfg(not(target_arch = "wasm32"))]
fn make_cpu(os: Arc<OsWindow>) -> Option<Cpu> {
    let context = softbuffer::Context::new(os.clone()).ok()?;
    let surface = softbuffer::Surface::new(&context, os).ok()?;
    Some(Cpu {
        surface,
        raster: RasterRenderer::new(),
        target: RasterTarget::new(1, 1),
    })
}

/// Whether the GPU is skipped (`ATRAMENT_RENDERER=cpu`).
#[cfg(not(target_arch = "wasm32"))]
fn cpu_asked() -> bool {
    std::env::var("ATRAMENT_RENDERER").is_ok_and(|v| v == "cpu")
}

/// The window's GPU, else its CPU presenter (natively).
#[cfg(not(target_arch = "wasm32"))]
fn make_presenter(os: &Arc<OsWindow>) -> (Option<Gpu>, Option<Cpu>) {
    let gpu = if cpu_asked() {
        None
    } else {
        pollster::block_on(make_gpu(os.clone()))
    };
    let cpu = if gpu.is_none() {
        make_cpu(os.clone())
    } else {
        None
    };
    (gpu, cpu)
}

type Report = Rc<RefCell<Option<Result<String, String>>>>;

/// A winit window as Atrament's platform window.
struct HostWindow {
    os: Arc<OsWindow>,
    /// (winit cannot read a title back on X11 or Wayland.)
    title: String,
    /// None until the device is ready (at once natively; the web's adapter answers later).
    gpu: Rc<RefCell<Option<Gpu>>>,
    /// The CPU presenter where there is no GPU.
    #[cfg(not(target_arch = "wasm32"))]
    cpu: Rc<RefCell<Option<Cpu>>>,
    adapter: Rc<RefCell<Option<A11yAdapter>>>,
    check: Option<Report>,
    cursor: CursorStyle,
    decorations: Decorations,
    desktop: Rc<RefCell<DesktopSettings>>,
    /// The page's hidden DOM of the semantic tree (no AccessKit adapter for the browser).
    #[cfg(target_arch = "wasm32")]
    web_a11y: Option<(Rc<crate::web::WebA11y>, web_sys::Element)>,
}

fn cursor_icon(c: CursorStyle) -> CursorIcon {
    match c {
        CursorStyle::Arrow | CursorStyle::None => CursorIcon::Default,
        CursorStyle::IBeam => CursorIcon::Text,
        CursorStyle::PointingHand => CursorIcon::Pointer,
        CursorStyle::Crosshair => CursorIcon::Crosshair,
        CursorStyle::OpenHand => CursorIcon::Grab,
        CursorStyle::ClosedHand => CursorIcon::Grabbing,
        CursorStyle::ResizeLeftRight => CursorIcon::EwResize,
        CursorStyle::ResizeUpDown => CursorIcon::NsResize,
        CursorStyle::ResizeColumn => CursorIcon::ColResize,
        CursorStyle::ResizeRow => CursorIcon::RowResize,
        CursorStyle::NotAllowed => CursorIcon::NotAllowed,
        CursorStyle::Wait => CursorIcon::Wait,
    }
}

impl HostWindow {
    /// The frame drawn by the CPU into softbuffer's buffer (0RGB words). The check reads the
    /// window back where softbuffer can (X11) and compares it with what was drawn.
    #[cfg(not(target_arch = "wasm32"))]
    fn present_cpu(&self, cpu: &mut Cpu, scene: &Scene, atlas: &mut Atlas) {
        use std::num::NonZeroU32;
        let size = self.os.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) else {
            return;
        };
        if cpu.surface.resize(nw, nh).is_err() {
            return;
        }
        if cpu.target.width != w as i32 || cpu.target.height != h as i32 {
            cpu.target.resize(w as i32, h as i32);
        }
        cpu.raster
            .render_target(scene, atlas, &mut cpu.target, WHITE, None);
        let Ok(mut buffer) = cpu.surface.buffer_mut() else {
            return;
        };
        for (out, p) in buffer.iter_mut().zip(&cpu.target.pixels) {
            *out = u32::from(p.r) << 16 | u32::from(p.g) << 8 | u32::from(p.b);
        }
        self.os.pre_present_notify();
        if buffer.present().is_err() {
            return;
        }
        if let Some(report) = &self.check
            && report.borrow().is_none()
        {
            let back = match cpu.surface.fetch() {
                Ok(words) => {
                    let largest = words
                        .iter()
                        .zip(&cpu.target.pixels)
                        .flat_map(|(&wd, p)| {
                            let (r, g, b) = ((wd >> 16) as u8, (wd >> 8) as u8, wd as u8);
                            [(r, p.r), (g, p.g), (b, p.b)].map(|(x, y)| x.abs_diff(y))
                        })
                        .max()
                        .unwrap_or(0);
                    (
                        largest,
                        format!("read back from the window: largest difference {largest}"),
                    )
                }
                Err(_) => (0, "presented (no read-back here)".to_string()),
            };
            let line = format!(
                "{w}×{h} at scale {} on the CPU (softbuffer): {} primitives; {}",
                self.os.scale_factor(),
                scene.len(),
                back.1
            );
            *report.borrow_mut() = Some(if back.0 == 0 { Ok(line) } else { Err(line) });
        }
    }
}

impl PlatformWindow for HostWindow {
    fn content_size(&self) -> Size {
        let s = self.os.inner_size();
        let k = self.os.scale_factor() as f32;
        Size {
            width: s.width as f32 / k,
            height: s.height as f32 / k,
        }
    }
    fn scale_factor(&self) -> f32 {
        self.os.scale_factor() as f32
    }
    fn is_active(&self) -> bool {
        self.os.has_focus()
    }
    fn request_frame(&mut self) {
        self.os.request_redraw();
    }
    fn present(&mut self, scene: &Scene, atlas: &mut Atlas) {
        let size = self.os.inner_size();
        let mut slot = self.gpu.borrow_mut();
        let Some(gpu) = slot.as_mut() else {
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(cpu) = self.cpu.borrow_mut().as_mut() {
                self.present_cpu(cpu, scene, atlas);
            }
            // (The device comes later: it asks for a frame then.)
            return;
        };
        if gpu.config.width != size.width.max(1) || gpu.config.height != size.height.max(1) {
            gpu.config.width = size.width.max(1);
            gpu.config.height = size.height.max(1);
            gpu.surface.configure(&gpu.context.device, &gpu.config);
        }
        let (w, h) = (gpu.config.width as i32, gpu.config.height as i32);
        let frame = gpu.builder.build(scene, atlas, w, h);
        std::mem::swap(gpu.builder.path_atlas_mut(), &mut gpu.paths);
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => {
                // (Outdated, lost, occluded: configured again at the next frame.)
                gpu.config.width = 0;
                std::mem::swap(gpu.builder.path_atlas_mut(), &mut gpu.paths);
                self.os.request_redraw();
                return;
            }
        };
        let view = texture.texture.create_view(&Default::default());
        gpu.renderer
            .render(&frame, atlas, &mut gpu.paths, &view, WHITE, 1.0);
        self.os.pre_present_notify();
        gpu.context.queue.present(texture);
        if let Some(report) = &self.check
            && report.borrow().is_none()
        {
            // The same frame offscreen against the CPU renderer.
            let target = Offscreen::new(&gpu.context, w, h);
            let mut offscreen = GpuRenderer::new(&gpu.context, wgpu::TextureFormat::Rgba8Unorm);
            offscreen.render(&frame, atlas, &mut gpu.paths, target.view(), WHITE, 1.0);
            let pixels = target.read(&gpu.context);
            let mut cpu = RasterTarget::new(w, h);
            RasterRenderer::new().render_target(scene, atlas, &mut cpu, WHITE, None);
            let largest = pixels
                .iter()
                .zip(&cpu.pixels)
                .flat_map(|(a, b)| {
                    [(a.r, b.r), (a.g, b.g), (a.b, b.b), (a.a, b.a)]
                        .map(|(x, y)| (x as i32 - y as i32).abs())
                })
                .max()
                .unwrap_or(0);
            let line = format!(
                "{w}×{h} at scale {} on {} ({:?}), surface {:?}: {} primitives, {} batches; GPU against CPU: largest difference {largest}",
                self.os.scale_factor(),
                gpu.context.adapter.name,
                gpu.context.adapter.backend,
                gpu.config.format,
                scene.len(),
                frame.batches.len()
            );
            *report.borrow_mut() = Some(if largest <= 2 { Ok(line) } else { Err(line) });
        }
        std::mem::swap(gpu.builder.path_atlas_mut(), &mut gpu.paths);
    }
    fn set_cursor(&mut self, cursor: CursorStyle) {
        if cursor != self.cursor {
            // None: hidden (a field being typed in, a video playing).
            if (cursor == CursorStyle::None) != (self.cursor == CursorStyle::None) {
                self.os.set_cursor_visible(cursor != CursorStyle::None);
            }
            self.cursor = cursor;
            self.os.set_cursor(cursor_icon(cursor));
        }
    }
    fn set_title(&mut self, title: &str) {
        self.title = title.to_string();
        self.os.set_title(title);
    }
    fn appearance(&self) -> Appearance {
        // The portal's (Linux), its dark from winit's theme where the system says (Windows, the
        // web; on Linux winit asks the same portal).
        // Windows' settings (the apps' theme, high contrast, animations, the text's scale).
        #[cfg(windows)]
        let mut a = crate::windows::appearance();
        #[cfg(not(windows))]
        let mut a = self.desktop.borrow().appearance;
        a.dark |= self.os.theme() == Some(winit::window::Theme::Dark) && !a.high_contrast;
        // The page's media queries (dark, reduced motion, contrast).
        #[cfg(target_arch = "wasm32")]
        {
            let page = crate::webinput::appearance_from_mask(crate::web::appearance_mask());
            a.dark |= page.dark;
            a.reduced_motion |= page.reduced_motion;
            a.high_contrast |= page.high_contrast;
        }
        a
    }
    fn decorations(&self) -> Decorations {
        self.decorations
    }
    fn start_move(&mut self) {
        let _ = self.os.drag_window();
    }
    fn start_resize(&mut self, edge: ResizeEdge) {
        let _ = self.os.drag_resize_window(match edge {
            ResizeEdge::Top => ResizeDirection::North,
            ResizeEdge::Bottom => ResizeDirection::South,
            ResizeEdge::Left => ResizeDirection::West,
            ResizeEdge::Right => ResizeDirection::East,
            ResizeEdge::TopLeft => ResizeDirection::NorthWest,
            ResizeEdge::TopRight => ResizeDirection::NorthEast,
            ResizeEdge::BottomLeft => ResizeDirection::SouthWest,
            ResizeEdge::BottomRight => ResizeDirection::SouthEast,
        });
    }
    fn minimize(&mut self) {
        self.os.set_minimized(true);
    }
    fn set_maximized(&mut self, on: bool) {
        self.os.set_maximized(on);
    }
    fn is_maximized(&self) -> bool {
        self.os.is_maximized()
    }
    fn title_bar_buttons(&self) -> TitleBarButtons {
        self.desktop.borrow().buttons.clone()
    }
    fn accessibility_changed(&mut self, _events: &[AccessibilityEvent], tree: &AccessibilityTree) {
        #[cfg(target_arch = "wasm32")]
        if let Some((a, area)) = &self.web_a11y {
            use winit::platform::web::WindowExtWebSys;
            let canvas = self.os.canvas().map(web_sys::Element::from);
            a.update(
                &crate::webaccessibility::dom_rows(tree),
                canvas.as_ref(),
                Some(area),
            );
            return;
        }
        let scale = self.os.scale_factor() as f32;
        let title = &self.title;
        if let Some(adapter) = self.adapter.borrow_mut().as_mut() {
            adapter.update_if_active(|| {
                atrament_ui::accesskit_bridge::tree_update(tree, scale, title)
            });
        }
    }
}

/// What the host keeps of a window between events.
struct Shared {
    id: AWindowId,
    os: Arc<OsWindow>,
    /// The window's GPU (dropped while the app is suspended: Android takes the surface away).
    gpu: Rc<RefCell<Option<Gpu>>>,
    #[cfg(not(target_arch = "wasm32"))]
    cpu: Rc<RefCell<Option<Cpu>>>,
    /// (Android's adapter sees no window events: only the window's half uses it there.)
    #[cfg_attr(target_os = "android", allow(dead_code))]
    adapter: Rc<RefCell<Option<A11yAdapter>>>,
    mouse: Point,
    pressed: Option<AButton>,
    modifiers: ModifiersState,
    last_click: Option<(Instant, Point, AButton, u32)>,
    touch: Option<u64>,
    ime: ime::ImeState,
    /// Files another app drags over the window (winit's file drops: X11's XDND, Windows' OLE),
    /// and those dropped, given to the app at the turn's end (winit tells them one by one).
    hovered_files: Vec<String>,
    dropped_files: Vec<String>,
    /// Wayland's text input of the host's own (winit's lacks the surrounding text).
    #[cfg(freedesktop)]
    text_input: Option<crate::textinput::WaylandTextInput>,
}

type Build = Box<dyn FnOnce(&mut App) -> AnyView>;

struct Host {
    app: App,
    platform: Rc<WinitPlatform>,
    #[cfg_attr(target_os = "android", allow(dead_code))]
    proxy: EventLoopProxy<UserEvent>,
    build: Option<Build>,
    options: HostOptions,
    windows: Vec<(WindowId, Shared)>,
    report: Report,
    started: Instant,
    exit: Rc<Cell<bool>>,
    desktop: Rc<RefCell<DesktopSettings>>,
    /// The page's hidden textarea (the web's keyboard and input method while a field has focus).
    #[cfg(target_arch = "wasm32")]
    web_text: Option<crate::web::WebText>,
    #[cfg(target_arch = "wasm32")]
    web_a11y: Option<Rc<crate::web::WebA11y>>,
    /// Android's input method: what AtramentView's editable holds, the last of its edits seen,
    /// the editor told (inputType, imeOptions; none: no field).
    #[cfg(target_os = "android")]
    android_ime: AndroidIme,
}

#[cfg(target_os = "android")]
#[derive(Default)]
struct AndroidIme {
    told: Option<crate::androidime::ImeMirror>,
    serial: i32,
    /// The version of the last text sent (a restart's).
    version: i32,
    editor: Option<(i32, i32)>,
}

fn button(b: MouseButton) -> Option<AButton> {
    Some(match b {
        MouseButton::Left => AButton::Left,
        MouseButton::Right => AButton::Right,
        MouseButton::Middle => AButton::Middle,
        MouseButton::Back => AButton::Back,
        MouseButton::Forward => AButton::Forward,
        MouseButton::Other(_) => return None,
    })
}

impl Host {
    /// Who draws the frames: as asked, else on Wayland whether the compositor offers server-side
    /// decorations (none on GNOME and weston: the app draws its title bar), else the system.
    fn decorations(&self, event_loop: &ActiveEventLoop) -> Decorations {
        if let Some(d) = self.options.decorations {
            return d;
        }
        #[cfg(freedesktop)]
        {
            use winit::platform::wayland::ActiveEventLoopExtWayland;
            if event_loop.is_wayland() && !crate::desktop::wayland_server_decorations() {
                return Decorations::Client;
            }
        }
        let _ = event_loop;
        Decorations::Server
    }

    fn open(&mut self, event_loop: &ActiveEventLoop, root: AnyView) {
        let decorations = self.decorations(event_loop);
        let attributes = OsWindow::default_attributes()
            .with_decorations(decorations == Decorations::Server)
            .with_title(self.options.title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(
                self.options.size.width as f64,
                self.options.size.height as f64,
            ))
            .with_visible(false);
        #[cfg(target_arch = "wasm32")]
        let attributes = {
            use winit::platform::web::WindowAttributesExtWebSys;
            attributes.with_append(true)
        };
        let os = Arc::new(event_loop.create_window(attributes).expect("a window"));
        #[cfg(target_arch = "wasm32")]
        {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowExtWebSys;
            let canvas = os
                .canvas()
                .and_then(|c| c.dyn_into::<web_sys::HtmlElement>().ok());
            if let Some(c) = &canvas {
                let _ = c.set_attribute("id", "atrament");
            }
            let proxy = self.proxy.clone();
            self.web_text = crate::web::WebText::new(canvas, move || {
                let _ = proxy.send_event(UserEvent::Wake);
            });
            *self.platform.web_push.borrow_mut() = self.web_text.as_ref().map(|t| t.pusher());
            self.web_a11y = self
                .web_text
                .as_ref()
                .and_then(|t| crate::web::WebA11y::new(t.pusher()))
                .map(Rc::new);
        }
        self.platform.clipboards.attach(&os);
        // AccessKit's adapter before the window is shown (accesskit_winit's rule). (On Android
        // AccessKit's delegate on AtramentActivity's view.)
        #[cfg(not(target_os = "android"))]
        let adapter = Some(accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &os,
            self.proxy.clone(),
        ));
        #[cfg(target_os = "android")]
        let adapter = self.platform.android.as_ref().and_then(|j| {
            let handler = AndroidA11y {
                proxy: self.proxy.clone(),
                window: os.id(),
            };
            j.with_view(|env, view| {
                accesskit_android::InjectingAdapter::new(env, view, handler.clone(), handler)
            })
        });
        let adapter = Rc::new(RefCell::new(adapter));
        os.set_visible(true);
        let gpu: Rc<RefCell<Option<Gpu>>> = Rc::default();
        #[cfg(not(target_arch = "wasm32"))]
        let cpu: Rc<RefCell<Option<Cpu>>> = Rc::default();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (g, c) = make_presenter(&os);
            assert!(
                g.is_some() || c.is_some(),
                "neither a GPU device nor a CPU presenter for the window"
            );
            *gpu.borrow_mut() = g;
            *cpu.borrow_mut() = c;
        }
        #[cfg(target_arch = "wasm32")]
        {
            let ready = make_gpu(os.clone());
            let (slot, os) = (gpu.clone(), os.clone());
            wasm_bindgen_futures::spawn_local(async move {
                let made = ready.await;
                crate::web::log(&match &made {
                    Some(g) => format!(
                        "atrament: {} ({:?}), surface {:?}",
                        g.context.adapter.name, g.context.adapter.backend, g.config.format
                    ),
                    None => "atrament: no GPU device for the canvas".into(),
                });
                *slot.borrow_mut() = made;
                os.request_redraw();
            });
        }
        let window_gpu = gpu.clone();
        #[cfg(not(target_arch = "wasm32"))]
        let window_cpu = cpu.clone();
        let window = HostWindow {
            os: os.clone(),
            title: self.options.title.clone(),
            gpu,
            #[cfg(not(target_arch = "wasm32"))]
            cpu,
            adapter: adapter.clone(),
            check: (self.options.check || self.options.report_to.is_some())
                .then(|| self.report.clone()),
            cursor: CursorStyle::Arrow,
            decorations,
            desktop: self.desktop.clone(),
            #[cfg(target_arch = "wasm32")]
            web_a11y: self.web_a11y.clone().zip(
                self.web_text
                    .as_ref()
                    .map(|t| web_sys::Element::from(t.area().clone())),
            ),
        };
        let id = self.app.open_window(Box::new(window), root);
        self.windows.push((
            os.id(),
            Shared {
                id,
                os: os.clone(),
                gpu: window_gpu,
                #[cfg(not(target_arch = "wasm32"))]
                cpu: window_cpu,
                adapter,
                mouse: pt(-1e9, -1e9),
                pressed: None,
                modifiers: ModifiersState::empty(),
                last_click: None,
                touch: None,
                hovered_files: Vec::new(),
                dropped_files: Vec::new(),
                ime: ime::ImeState {
                    allowed: false,
                    purpose: atrament_ui::platform::InputPurpose::Text,
                    cursor_area: None,
                },
                #[cfg(freedesktop)]
                text_input: if std::env::var_os("ATRAMENT_WINIT_IME").is_some() {
                    None
                } else {
                    crate::textinput::WaylandTextInput::new(&os)
                },
            },
        ));
        os.request_redraw();
    }

    fn shared(&mut self, id: WindowId) -> Option<&mut Shared> {
        self.windows
            .iter_mut()
            .find(|(w, _)| *w == id)
            .map(|(_, s)| s)
    }

    /// Runs the tasks posted and the timers due; when the next timer is.
    fn run_due(&mut self) -> Option<Instant> {
        for _ in 0..1000 {
            let task = self.platform.tasks.borrow_mut().pop_front();
            let task = task.or_else(|| {
                let mut timers = self.platform.timers.borrow_mut();
                let due = timers
                    .keys()
                    .next()
                    .copied()
                    .filter(|(at, _)| *at <= Instant::now());
                due.map(|k| {
                    timers.remove(&k);
                    k.1
                })
            });
            match task {
                Some(t) => self.app.run_task(t),
                None => break,
            }
        }
        self.platform
            .timers
            .borrow()
            .keys()
            .next()
            .map(|(at, _)| *at)
    }

    /// The input method told where the focused element is, whether it takes text.
    fn update_ime(&mut self, id: WindowId) {
        #[cfg(target_arch = "wasm32")]
        {
            self.sync_web_text(id);
            return;
        }
        #[cfg(target_os = "android")]
        {
            self.sync_android_ime(id, false);
            return;
        }
        #[cfg(freedesktop)]
        if self.shared(id).is_some_and(|s| s.text_input.is_some()) {
            self.sync_text_input(id);
            return;
        }
        #[allow(unreachable_code)]
        let Some(s) = self.shared(id) else {
            return;
        };
        let (aid, os, old) = (s.id, s.os.clone(), s.ime);
        let state = ime::ime_state(&mut self.app, aid);
        if state.allowed != old.allowed {
            os.set_ime_allowed(state.allowed);
        }
        if state.allowed && state.purpose != old.purpose {
            os.set_ime_purpose(ime::ime_purpose(state.purpose));
        }
        if let Some(r) = state.cursor_area
            && Some(r) != old.cursor_area
        {
            os.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(r.left() as f64, r.top() as f64),
                winit::dpi::LogicalSize::new(r.width().max(1.0) as f64, r.height() as f64),
            );
        }
        if let Some(s) = self.shared(id) {
            s.ime = state;
        }
    }

    /// The page's textarea mirrors the focused field (none: the canvas has the keyboard), at its
    /// caret.
    #[cfg(target_arch = "wasm32")]
    fn sync_web_text(&mut self, id: WindowId) {
        let Some(aid) = self.shared(id).map(|s| s.id) else {
            return;
        };
        let state = ime::ime_state(&mut self.app, aid);
        let mirror = if state.allowed {
            self.app
                .update_window(aid, |w, cx| crate::webinput::mirror(w, cx, 100))
                .flatten()
        } else {
            None
        };
        if let Some(t) = &self.web_text {
            t.sync(mirror, state.cursor_area);
        }
    }

    /// The textarea's events since the last turn, to the focused element.
    #[cfg(target_arch = "wasm32")]
    fn web_events(&mut self) {
        use crate::web::WebEvent;
        use crate::webinput::{self, MirrorEdit};
        let Some(events) = self.web_text.as_ref().map(|t| t.take()) else {
            return;
        };
        let Some((id, aid)) = self.windows.clone_ids().first().copied() else {
            return;
        };
        let stroke = |host: &mut Host, k: atrament_ui::Keystroke| {
            host.dispatch(
                id,
                PlatformInput::KeyDown(atrament_ui::KeyDownEvent {
                    keystroke: k.clone(),
                    is_repeat: false,
                }),
            );
            host.dispatch(
                id,
                PlatformInput::KeyUp(atrament_ui::KeyUpEvent { keystroke: k }),
            );
        };
        for e in events {
            match e {
                WebEvent::Key {
                    down,
                    key,
                    code,
                    mask,
                    repeat,
                } => {
                    let mods = webinput::modifiers_from_mask(mask);
                    let Some(k) = webinput::keystroke_from_dom(&key, &code, mods) else {
                        self.dispatch(
                            id,
                            PlatformInput::ModifiersChanged(atrament_ui::ModifiersChangedEvent {
                                modifiers: mods,
                            }),
                        );
                        continue;
                    };
                    let tab = down && k.key == "tab";
                    let back = mods.shift;
                    let input = if down {
                        PlatformInput::KeyDown(atrament_ui::KeyDownEvent {
                            keystroke: k,
                            is_repeat: repeat,
                        })
                    } else {
                        PlatformInput::KeyUp(atrament_ui::KeyUpEvent { keystroke: k })
                    };
                    if !self.dispatch(id, input) && tab {
                        self.app.update_window(aid, |w, _| {
                            if back {
                                w.focus_previous();
                            } else {
                                w.focus_next();
                            }
                        });
                    }
                }
                WebEvent::Edited {
                    value,
                    start,
                    end,
                    composition,
                } => {
                    let Some(before) = self.web_text.as_ref().and_then(|t| t.mirror()) else {
                        continue;
                    };
                    let (s, e) = (
                        webinput::utf16_to_byte(&value, start as usize),
                        webinput::utf16_to_byte(&value, end as usize),
                    );
                    let edit = self
                        .app
                        .update_window(aid, |w, cx| {
                            webinput::mirror_edited(
                                w,
                                cx,
                                &before,
                                &value,
                                s,
                                e,
                                composition.as_deref(),
                            )
                        })
                        .unwrap_or(MirrorEdit::None);
                    if let Some(t) = &self.web_text {
                        t.edited(&value, s, e);
                    }
                    if edit == MirrorEdit::Backspace {
                        stroke(
                            self,
                            atrament_ui::Keystroke::parse("backspace").unwrap_or_default(),
                        );
                    }
                }
                WebEvent::Commit(text) => {
                    self.app
                        .update_window(aid, |w, cx| webinput::commit(w, cx, &text));
                }
                WebEvent::Enter => stroke(
                    self,
                    atrament_ui::Keystroke::parse("enter").unwrap_or_default(),
                ),
                WebEvent::Paste(text) => {
                    self.platform.clipboards.paste(&text);
                    stroke(
                        self,
                        atrament_ui::Keystroke::parse("ctrl-v").unwrap_or_default(),
                    );
                }
                WebEvent::Picked { id: pick, urls } => {
                    let answer = self.platform.picks.borrow_mut().remove(&pick);
                    if let Some(answer) = answer {
                        answer.send(urls, &*self.platform);
                    }
                }
                WebEvent::A11yEnable => {
                    self.app.update_window(aid, |w, _| {
                        w.set_accessibility_enabled(true);
                        w.refresh();
                    });
                }
                WebEvent::A11yAction { id: node, focus } => {
                    let Some(node) = crate::webaccessibility::node_id_from_dom(&node) else {
                        continue;
                    };
                    let action = if focus {
                        atrament_ui::AccessibilityAction::Focus
                    } else {
                        atrament_ui::AccessibilityAction::Click
                    };
                    self.app.update_window(aid, |w, cx| {
                        w.perform_accessibility_action(
                            node,
                            &atrament_ui::AccessibilityActionRequest::new(action),
                            cx,
                        )
                    });
                }
            }
        }
        self.update_ime(id);
    }

    /// AtramentView's editable told the focused field (what differs from what it holds), the
    /// editor turned on or off; `show`: the keyboard shown again (a tap on the field).
    #[cfg(target_os = "android")]
    fn sync_android_ime(&mut self, id: WindowId, show: bool) {
        use crate::androidime::{self, ImeSync};
        use crate::webinput::byte_to_utf16;
        let Some(j) = self.platform.android.clone() else {
            return;
        };
        let Some(aid) = self.shared(id).map(|s| s.id) else {
            return;
        };
        let state = ime::ime_state(&mut self.app, aid);
        let told = self.android_ime.told.clone();
        let now = if state.allowed {
            self.app
                .update_window(aid, |w, cx| {
                    androidime::take_mirror(w, cx, told.as_ref(), 4096)
                })
                .flatten()
        } else {
            None
        };
        let serial = self.android_ime.serial;
        let mut version = self.android_ime.version;
        let mut send = |m: &androidime::ImeMirror, restart: bool| {
            let u = |b: usize| byte_to_utf16(&m.text, b) as i32;
            let c = m.composing.map_or((-1, -1), |(a, b)| (u(a), u(b)));
            if restart {
                version = version.wrapping_add(1);
            }
            let sel = (u(m.selection.0), u(m.selection.1));
            j.set_text_state(&m.text, sel, c, restart, serial, version);
        };
        match androidime::sync(told.as_ref(), now.as_ref()) {
            ImeSync::None => {}
            ImeSync::Selection(m) => send(&m, false),
            ImeSync::Restart(m) => send(&m, true),
            ImeSync::Off => {}
        }
        self.android_ime.version = version;
        self.android_ime.told = now;
        let editor = state
            .allowed
            .then(|| androidime::editor_info(state.purpose));
        if editor != self.android_ime.editor || (show && editor.is_some()) {
            let (t, o) = editor.unwrap_or((0, 0));
            j.set_editor(t, o);
            self.android_ime.editor = editor;
        }
    }

    /// What AtramentActivity sent: the input method's edits, the pickers' answers.
    #[cfg(target_os = "android")]
    fn android_events(&mut self) {
        use crate::android::AndroidEvent;
        use crate::webinput::utf16_to_byte;
        let Some((id, aid)) = self.windows.clone_ids().first().copied() else {
            return;
        };
        for e in crate::android::take_events() {
            match e {
                AndroidEvent::Edited {
                    text,
                    selection,
                    composing,
                    serial,
                    version,
                } => {
                    self.android_ime.serial = serial;
                    let Some(before) = self.android_ime.told.clone() else {
                        continue;
                    };
                    if version != self.android_ime.version {
                        // Made on text the app has changed since (its restart crossed the edit):
                        // the field's text wins, the editable is told it again.
                        self.android_ime.told = None;
                        continue;
                    }
                    let b = |u: i32| utf16_to_byte(&text, u.max(0) as usize);
                    let comp = (composing.0 >= 0 && composing.1 >= 0)
                        .then(|| (b(composing.0), b(composing.1)));
                    let after = before.edited(&text, (b(selection.0), b(selection.1)), comp);
                    let a = after.clone();
                    self.app.update_window(aid, move |w, cx| {
                        crate::androidime::apply_edit(w, cx, &before, &a)
                    });
                    self.android_ime.told = Some(after);
                }
                AndroidEvent::Key(k) => {
                    if let Some(k) = atrament_ui::Keystroke::parse(&k) {
                        self.dispatch(
                            id,
                            PlatformInput::KeyDown(atrament_ui::KeyDownEvent {
                                keystroke: k.clone(),
                                is_repeat: false,
                            }),
                        );
                        self.dispatch(
                            id,
                            PlatformInput::KeyUp(atrament_ui::KeyUpEvent { keystroke: k }),
                        );
                    }
                }
                AndroidEvent::Picked { id: pick, uris } => {
                    let answer = self.platform.picks.borrow_mut().remove(&pick);
                    if let Some(answer) = answer {
                        answer.send(uris, &*self.platform);
                    }
                }
            }
        }
        self.update_ime(id);
    }

    /// The host's Wayland text input told the focused element's state (`textinput.rs`).
    #[cfg(freedesktop)]
    fn sync_text_input(&mut self, id: WindowId) {
        let Some(aid) = self.shared(id).map(|s| s.id) else {
            return;
        };
        let ime = ime::ime_state(&mut self.app, aid);
        let surrounding = if ime.allowed {
            self.app
                .update_window(aid, |w, cx| crate::imeedit::surrounding_of(w, cx, 4000))
                .flatten()
        } else {
            None
        };
        let state = surrounding.map(|surrounding| {
            let r = ime.cursor_area.unwrap_or_default();
            crate::textinput::TextInputState {
                surrounding,
                cursor: (
                    r.left().round() as i32,
                    r.top().round() as i32,
                    r.width().max(1.0).round() as i32,
                    r.height().round() as i32,
                ),
                content: crate::imeedit::content_type_of(ime.purpose),
            }
        });
        if let Some(t) = self.shared(id).and_then(|s| s.text_input.as_mut()) {
            t.update(state);
        }
    }

    /// The Wayland text inputs' events since the last turn: each done's edits applied to the
    /// focused element (an empty done only ends a preedit shown: no reply otherwise, or the input
    /// method and the field would answer each other forever), the reply sent from the frame
    /// after (the caret's rectangle laid out).
    #[cfg(freedesktop)]
    fn text_input_turns(&mut self) {
        for (id, aid) in self.windows.clone_ids() {
            let Some(turn) = self
                .shared(id)
                .and_then(|s| s.text_input.as_mut())
                .map(|t| t.turn())
            else {
                continue;
            };
            let mut applied = false;
            for e in turn.done {
                let edited = self
                    .app
                    .update_window(aid, |w, cx| {
                        let marked = w
                            .input_handler()
                            .is_some_and(|h| h.borrow_mut().marked_range(cx).is_some());
                        (!e.is_empty() || marked) && crate::imeedit::apply_ime_events(w, cx, &e)
                    })
                    .unwrap_or(false);
                applied |= edited;
            }
            if let Some(s) = self.shared(id) {
                if applied && let Some(t) = s.text_input.as_mut() {
                    t.applied();
                }
                if applied {
                    s.os.request_redraw();
                }
            }
            if turn.focus_changed {
                self.update_ime(id);
            }
        }
    }

    /// Where a drag from another app is (winit tells no place: the pointer's last, else the
    /// window's centre).
    fn drop_point(&mut self, id: WindowId) -> Point {
        let Some(s) = self.shared(id) else {
            return pt(0.0, 0.0);
        };
        if s.mouse.x > -1e8 {
            return s.mouse;
        }
        let size = s.os.inner_size();
        let k = s.os.scale_factor() as f32;
        pt(size.width as f32 / k / 2.0, size.height as f32 / k / 2.0)
    }

    /// The files dropped this turn, to the app as one drop.
    fn drop_files(&mut self) {
        for (id, aid) in self.windows.clone_ids() {
            let files = match self.shared(id) {
                Some(s) if !s.dropped_files.is_empty() => {
                    s.hovered_files.clear();
                    std::mem::take(&mut s.dropped_files)
                }
                _ => continue,
            };
            let at = self.drop_point(id);
            let data = crate::drops::file_data(&files);
            self.app.update_window(aid, |w, cx| {
                w.drag_moved(at, cx);
                w.dropped(at, &data, atrament_ui::platform::DropAction::Copy, cx)
            });
        }
    }

    fn dispatch(&mut self, id: WindowId, input: PlatformInput) -> bool {
        let Some(aid) = self.shared(id).map(|s| s.id) else {
            return false;
        };
        let taken = self.app.dispatch_input(aid, &input);
        self.update_ime(id);
        taken
    }
}

impl ApplicationHandler<UserEvent> for Host {
    fn new_events(&mut self, _: &ActiveEventLoop, _: StartCause) {}

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(build) = self.build.take() {
            let root = build(&mut self.app);
            self.open(event_loop, root);
        } else {
            // Back from the background (Android): a new surface for each window.
            #[cfg(not(target_arch = "wasm32"))]
            for (_, s) in &self.windows {
                if s.gpu.borrow().is_none() && s.cpu.borrow().is_none() {
                    let (g, c) = make_presenter(&s.os);
                    *s.gpu.borrow_mut() = g;
                    *s.cpu.borrow_mut() = c;
                    s.os.request_redraw();
                }
            }
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        // Android takes the windows' surfaces away until the app is resumed.
        if cfg!(target_os = "android") {
            for (_, s) in &self.windows {
                s.gpu.borrow_mut().take();
                #[cfg(not(target_arch = "wasm32"))]
                s.cpu.borrow_mut().take();
            }
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, event: UserEvent) {
        let e = match event {
            UserEvent::AccessKit(e) => e,
            UserEvent::Desktop(appearance, buttons) => {
                let changed = {
                    let mut d = self.desktop.borrow_mut();
                    let changed = d.appearance != appearance || d.buttons != buttons;
                    *d = DesktopSettings {
                        appearance,
                        buttons,
                    };
                    changed
                };
                if changed {
                    for (_, aid) in self.windows.clone_ids() {
                        self.app.update_window(aid, |w, _| w.appearance_changed());
                    }
                }
                return;
            }
            UserEvent::Picked(id, paths) => {
                let answer = self.platform.picks.borrow_mut().remove(&id);
                if let Some(answer) = answer {
                    answer.send(paths, &*self.platform);
                }
                return;
            }
            UserEvent::Wake => {
                #[cfg(target_arch = "wasm32")]
                self.web_events();
                #[cfg(target_os = "android")]
                self.android_events();
                return;
            }
        };
        let Some(aid) = self.shared(e.window_id).map(|s| s.id) else {
            return;
        };
        if std::env::var_os("ATRAMENT_DEBUG").is_some() {
            eprintln!("accesskit: {:?}", e.window_event);
        }
        match e.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                self.app
                    .update_window(aid, |w, _| w.set_accessibility_enabled(true));
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                self.app
                    .update_window(aid, |w, _| w.set_accessibility_enabled(false));
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                self.app.update_window(aid, |w, cx| {
                    let found = atrament_ui::accesskit_bridge::action_request(
                        w.accessibility_tree(),
                        &request,
                    );
                    if let Some((node, r)) = found {
                        w.perform_accessibility_action(node, &r, cx);
                    }
                });
                self.update_ime(e.window_id);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        #[cfg(not(target_os = "android"))]
        if let Some(s) = self.shared(id) {
            let os = s.os.clone();
            if let Some(a) = s.adapter.borrow_mut().as_mut() {
                a.process_event(&os, &event);
            }
        }
        let Some(aid) = self.shared(id).map(|s| s.id) else {
            return;
        };
        let scale = self.shared(id).map_or(1.0, |s| s.os.scale_factor()) as f32;
        let logical = |x: f64, y: f64| pt(x as f32 / scale, y as f32 / scale);
        match event {
            WindowEvent::CloseRequested => {
                self.app.close_window(aid);
                self.windows.retain(|(w, _)| *w != id);
                if self.windows.is_empty() {
                    event_loop.exit();
                }
            }
            WindowEvent::RedrawRequested => {
                self.app.draw_window(aid);
                self.update_ime(id);
                if self.options.report_to.is_some() && self.report.borrow().is_some() {
                    let line = match &*self.report.borrow() {
                        Some(Ok(l)) => format!("ok {l}\n"),
                        Some(Err(l)) => format!("FAIL {l}\n"),
                        None => String::new(),
                    };
                    if let Some(path) = self.options.report_to.take() {
                        let _ = std::fs::write(&path, line);
                    }
                }
                if self.options.check && self.report.borrow().is_some() {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.app.update_window(aid, |w, _| w.resized());
            }
            WindowEvent::Focused(on) => {
                self.app.update_window(aid, |w, _| w.active_changed(on));
            }
            WindowEvent::ThemeChanged(_) => {
                self.app.update_window(aid, |w, _| w.appearance_changed());
            }
            WindowEvent::ModifiersChanged(m) => {
                let state = m.state();
                if let Some(s) = self.shared(id) {
                    s.modifiers = state;
                }
                self.dispatch(
                    id,
                    PlatformInput::ModifiersChanged(atrament_ui::ModifiersChangedEvent {
                        modifiers: keys::modifiers(state),
                    }),
                );
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let mods = self
                    .shared(id)
                    .map_or(ModifiersState::empty(), |s| s.modifiers);
                let tab = matches!(event.logical_key, Key::Named(NamedKey::Tab))
                    && event.state == ElementState::Pressed;
                let taken =
                    keys::key_input(&event, mods).is_some_and(|input| self.dispatch(id, input));
                if tab && !taken {
                    // Tab nothing took moves the focus (Shift+Tab back), in paint order.
                    self.app.update_window(aid, |w, _| {
                        if mods.shift_key() {
                            w.focus_previous();
                        } else {
                            w.focus_next();
                        }
                    });
                    self.update_ime(id);
                }
            }
            WindowEvent::Ime(e) => {
                ime::apply_ime(&mut self.app, aid, &e);
                self.update_ime(id);
            }
            WindowEvent::HoveredFile(path) => {
                let first = self.shared(id).is_some_and(|s| s.hovered_files.is_empty());
                let at = self.drop_point(id);
                if let Some(s) = self.shared(id) {
                    s.hovered_files.push(path.to_string_lossy().into_owned());
                }
                if first {
                    self.app.update_window(aid, |w, cx| {
                        w.drag_entered(at, crate::drops::file_offer(), cx)
                    });
                }
            }
            WindowEvent::HoveredFileCancelled => {
                if let Some(s) = self.shared(id) {
                    s.hovered_files.clear();
                }
                self.app.update_window(aid, |w, _| w.drag_left());
            }
            WindowEvent::DroppedFile(path) => {
                let entered = self.shared(id).is_some_and(|s| !s.hovered_files.is_empty());
                if !entered {
                    // (Windows tells no hover before a drop of files from some sources.)
                    let at = self.drop_point(id);
                    self.app.update_window(aid, |w, cx| {
                        w.drag_entered(at, crate::drops::file_offer(), cx)
                    });
                }
                if let Some(s) = self.shared(id) {
                    s.hovered_files.push(String::new());
                    s.dropped_files.push(path.to_string_lossy().into_owned());
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = logical(position.x, position.y);
                let (pressed, mods) = match self.shared(id) {
                    Some(s) => {
                        s.mouse = p;
                        (s.pressed, s.modifiers)
                    }
                    None => return,
                };
                self.dispatch(
                    id,
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: p,
                        pressed_button: pressed,
                        modifiers: keys::modifiers(mods),
                        ..Default::default()
                    }),
                );
            }
            WindowEvent::CursorLeft { .. } => {
                let mods = self
                    .shared(id)
                    .map_or(ModifiersState::empty(), |s| s.modifiers);
                self.dispatch(
                    id,
                    PlatformInput::MouseExit(MouseExitEvent {
                        position: pt(-1e9, -1e9),
                        modifiers: keys::modifiers(mods),
                    }),
                );
            }
            WindowEvent::MouseInput {
                state, button: b, ..
            } => {
                let Some(b) = button(b) else {
                    return;
                };
                let interval = self.platform.double_click_interval();
                let Some(s) = self.shared(id) else {
                    return;
                };
                let (p, mods) = (s.mouse, keys::modifiers(s.modifiers));
                if state == ElementState::Pressed {
                    // Two presses of one button close in time and place: a double (triple) click.
                    let now = Instant::now();
                    let count = match s.last_click {
                        Some((at, q, lb, n))
                            if lb == b
                                && now - at <= interval
                                && (q.x - p.x).abs() <= 4.0
                                && (q.y - p.y).abs() <= 4.0 =>
                        {
                            n % 3 + 1
                        }
                        _ => 1,
                    };
                    s.last_click = Some((now, p, b, count));
                    s.pressed = Some(b);
                    self.dispatch(
                        id,
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: b,
                            position: p,
                            modifiers: mods,
                            click_count: count,
                            ..Default::default()
                        }),
                    );
                } else {
                    let count = s.last_click.map_or(1, |c| c.3);
                    s.pressed = None;
                    self.dispatch(
                        id,
                        PlatformInput::MouseUp(MouseUpEvent {
                            button: b,
                            position: p,
                            modifiers: mods,
                            click_count: count,
                            ..Default::default()
                        }),
                    );
                }
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let Some(s) = self.shared(id) else {
                    return;
                };
                let (p, mods) = (s.mouse, keys::modifiers(s.modifiers));
                // A line is 40 px (three lines of text a notch); positive y scrolls down the
                // content (winit's is the other way).
                let (d, precise) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (pt(-x * 40.0, -y * 40.0), false),
                    MouseScrollDelta::PixelDelta(q) => (logical(-q.x, -q.y), true),
                };
                let phase = match phase {
                    TouchPhase::Started => ATouchPhase::Started,
                    TouchPhase::Ended | TouchPhase::Cancelled => ATouchPhase::Ended,
                    TouchPhase::Moved => ATouchPhase::Moved,
                };
                self.dispatch(
                    id,
                    PlatformInput::ScrollWheel(ScrollWheelEvent {
                        position: p,
                        delta: d,
                        precise,
                        phase,
                        modifiers: mods,
                    }),
                );
            }
            WindowEvent::Touch(t) => {
                let time = self.started.elapsed();
                let p = logical(t.location.x, t.location.y);
                let Some(s) = self.shared(id) else {
                    return;
                };
                // One finger at a time: the first down until it lifts.
                match t.phase {
                    TouchPhase::Started if s.touch.is_none() => {
                        s.touch = Some(t.id);
                        self.dispatch(
                            id,
                            PlatformInput::MouseDown(MouseDownEvent {
                                position: p,
                                pointer: PointerKind::Touch,
                                time,
                                ..Default::default()
                            }),
                        );
                    }
                    TouchPhase::Moved if s.touch == Some(t.id) => {
                        self.dispatch(
                            id,
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position: p,
                                pressed_button: Some(AButton::Left),
                                pointer: PointerKind::Touch,
                                time,
                                ..Default::default()
                            }),
                        );
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled if s.touch == Some(t.id) => {
                        s.touch = None;
                        self.dispatch(
                            id,
                            PlatformInput::MouseUp(MouseUpEvent {
                                position: p,
                                pointer: PointerKind::Touch,
                                time,
                                cancelled: t.phase == TouchPhase::Cancelled,
                                ..Default::default()
                            }),
                        );
                        // A tap on a field brings the keyboard back (hidden by Back).
                        #[cfg(target_os = "android")]
                        if t.phase == TouchPhase::Ended {
                            self.sync_android_ime(id, true);
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::PinchGesture { delta, phase, .. } => {
                let Some(s) = self.shared(id) else {
                    return;
                };
                let (p, mods) = (s.mouse, keys::modifiers(s.modifiers));
                self.dispatch(
                    id,
                    PlatformInput::Pinch(PinchEvent {
                        position: p,
                        scale: (1.0 + delta) as f32,
                        phase: match phase {
                            TouchPhase::Started => ATouchPhase::Started,
                            TouchPhase::Moved => ATouchPhase::Moved,
                            _ => ATouchPhase::Ended,
                        },
                        modifiers: mods,
                        pointer: PointerKind::Mouse,
                    }),
                );
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(freedesktop)]
        self.text_input_turns();
        self.drop_files();
        let next = self.run_due();
        for (id, _) in self.windows.clone_ids() {
            self.update_ime(id);
        }
        if let Some(limit) = self.options.run_for
            && self.started.elapsed() >= limit
        {
            self.exit.set(true);
        }
        if self.exit.get() {
            event_loop.exit();
            return;
        }
        let wake = match (next, self.options.run_for) {
            (Some(n), Some(limit)) => Some(n.min(self.started + limit)),
            (n, Some(limit)) => n.or(Some(self.started + limit)),
            (n, None) => n,
        };
        event_loop.set_control_flow(match wake {
            Some(at) => ControlFlow::WaitUntil(at),
            None => ControlFlow::Wait,
        });
    }
}

/// AccessKit's requests on Android (the UI thread's) to the loop, as accesskit_winit's are.
#[cfg(target_os = "android")]
#[derive(Clone)]
struct AndroidA11y {
    proxy: EventLoopProxy<UserEvent>,
    window: WindowId,
}

#[cfg(target_os = "android")]
impl AndroidA11y {
    fn send(&self, window_event: accesskit_winit::WindowEvent) {
        let _ = self
            .proxy
            .send_event(UserEvent::AccessKit(accesskit_winit::Event {
                window_id: self.window,
                window_event,
            }));
    }
}

#[cfg(target_os = "android")]
impl accesskit::ActivationHandler for AndroidA11y {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        // (The tree comes from the loop: the next frame's update, a full one.)
        self.send(accesskit_winit::WindowEvent::InitialTreeRequested);
        None
    }
}

#[cfg(target_os = "android")]
impl accesskit::ActionHandler for AndroidA11y {
    fn do_action(&mut self, request: accesskit::ActionRequest) {
        self.send(accesskit_winit::WindowEvent::ActionRequested(request));
    }
}

trait WindowIds {
    fn clone_ids(&self) -> Vec<(WindowId, AWindowId)>;
}

impl WindowIds for Vec<(WindowId, Shared)> {
    fn clone_ids(&self) -> Vec<(WindowId, AWindowId)> {
        self.iter().map(|(w, s)| (*w, s.id)).collect()
    }
}

/// The window's GPU: an adapter for its surface, a device, the surface configured in a format that
/// stores the scene's sRGB bytes as they are, the renderer. On the web WebGPU where the browser has
/// it, else WebGL2 (`?renderer=webgl2` asks for WebGL2).
async fn make_gpu(os: Arc<OsWindow>) -> Option<Gpu> {
    #[cfg(not(target_arch = "wasm32"))]
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    #[cfg(target_arch = "wasm32")]
    let instance = {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        if crate::web::query_param("renderer").as_deref() == Some("webgl2") {
            desc.backends = wgpu::Backends::GL;
            wgpu::Instance::new(desc)
        } else {
            desc.backends = wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL;
            wgpu::util::new_instance_with_webgpu_detection(desc).await
        }
    };
    let surface = instance.create_surface(os.clone()).ok()?;
    let gpu_adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .ok()?;
    let context = GpuContext::request(&gpu_adapter).await?;
    let caps = surface.get_capabilities(&gpu_adapter);
    // The scene's colours are sRGB bytes already: a format that stores them as they are.
    let format = [
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
    ]
    .into_iter()
    .find(|f| caps.formats.contains(f))
    .or_else(|| caps.formats.first().copied())?;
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
    Some(Gpu {
        surface,
        config,
        context,
        renderer,
        builder: GpuFrameBuilder::new(),
        paths: Atlas::new(1024),
    })
}

/// Runs an App with one window showing what `build` makes, until the window closes (or the check
/// is done, or `run_for` is over); the check's report, if it was asked for.
pub fn run(
    options: HostOptions,
    fonts: FontCollection,
    build: impl FnOnce(&mut App) -> AnyView + 'static,
) -> Option<Result<String, String>> {
    #[cfg_attr(not(target_os = "android"), allow(unused_mut))]
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    #[cfg(target_os = "android")]
    {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        if let Some(app) = options.android_app.clone() {
            builder.with_android_app(app);
        }
    }
    let event_loop = builder
        .build()
        .expect("an event loop (a Wayland or X11 session)");
    let proxy = event_loop.create_proxy();
    #[cfg(target_os = "android")]
    let android = options
        .android_app
        .as_ref()
        .and_then(crate::android::Jni::new)
        .map(Rc::new);
    #[cfg(target_os = "android")]
    {
        let proxy = std::sync::Mutex::new(proxy.clone());
        crate::android::set_wake(move || {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Wake);
            }
        });
    }
    let platform = Rc::new(WinitPlatform {
        start: Instant::now(),
        tasks: RefCell::new(VecDeque::new()),
        timers: RefCell::new(BTreeMap::new()),
        clipboards: Clipboards::default(),
        proxy: proxy.clone(),
        #[cfg(target_os = "android")]
        android,
        picks: RefCell::default(),
        next_pick: Cell::new(1),
        #[cfg(target_arch = "wasm32")]
        web_push: RefCell::new(None),
        #[cfg(target_arch = "wasm32")]
        me: RefCell::new(std::rc::Weak::new()),
    });
    #[cfg(target_arch = "wasm32")]
    {
        *platform.me.borrow_mut() = Rc::downgrade(&platform);
    }
    // The desktop's settings on a thread of their own (a portal answers within a second; the
    // window does not wait for it).
    #[cfg(freedesktop)]
    {
        let proxy = proxy.clone();
        let _ = std::thread::Builder::new()
            .name("atrament-desktop".into())
            .spawn(move || {
                let (appearance, buttons) = crate::desktop::settings();
                let _ = proxy.send_event(UserEvent::Desktop(appearance, buttons));
            });
    }
    let app = App::new(platform.clone(), fonts);
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut host = Host {
        app,
        platform,
        proxy,
        build: Some(Box::new(build)),
        options,
        windows: Vec::new(),
        report: Rc::new(RefCell::new(None)),
        started: Instant::now(),
        exit: Rc::new(Cell::new(false)),
        desktop: Rc::default(),
        #[cfg(target_arch = "wasm32")]
        web_text: None,
        #[cfg(target_arch = "wasm32")]
        web_a11y: None,
        #[cfg(target_os = "android")]
        android_ime: AndroidIme::default(),
    };
    #[cfg(target_arch = "wasm32")]
    {
        // The page's loop: returns at once, the app lives on in the browser's events.
        use winit::platform::web::EventLoopExtWebSys;
        event_loop.spawn_app(host);
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        event_loop.run_app(&mut host).expect("the event loop");
        // The system clipboard lets go of winit's display before the loop closes it.
        host.platform.clipboards.detach();
        host.report.borrow_mut().take()
    }
}
