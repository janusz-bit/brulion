//! `QrCodeView` (`src/app/qr/qrcodeview.h`): encodes a text into one QR code, computes whole
//! device pixels per module so no module is blurred or uneven at fractional DPI scales, builds a
//! grayscale picture with quiet zone, and produces a run-merged paint plan / sharp RGBA raster
//! matching the C++ `QQuickPaintedItem`.

use brulion_qr::{Code, QUIET_ZONE, encode};

/// Signals emitted by [`QrCodeView`], drained in order via [`QrCodeView::take_events`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewEvent {
    TextChanged,
    CodeChanged,
    ModulePixelsChanged,
    RepaintRequested,
}

/// An 8-bit grayscale picture of a QR code with its quiet zone (`0` = black, `255` = white).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrPicture {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl QrPicture {
    /// Grayscale pixel at `(x, y)` (`0` black .. `255` white).
    pub fn pixel(&self, x: i32, y: i32) -> u8 {
        self.pixels[(y as usize) * (self.width as usize) + (x as usize)]
    }
}

/// An integer rectangle in device pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DeviceRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl DeviceRect {
    /// Converts device pixels to logical coordinates for a painter with `device_pixel_ratio`.
    pub fn to_logical(self, device_pixel_ratio: f64) -> LogicalRect {
        LogicalRect {
            x: f64::from(self.x) / device_pixel_ratio,
            y: f64::from(self.y) / device_pixel_ratio,
            width: f64::from(self.width) / device_pixel_ratio,
            height: f64::from(self.height) / device_pixel_ratio,
        }
    }
}

/// A rectangle in logical pixels (`QRectF`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogicalRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Sharp RGBA8888 canvas buffer (`[r, g, b, a]` per pixel, row-major).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaBuffer {
    pub width: i32,
    pub height: i32,
    /// `width * height * 4` bytes, RGBA.
    pub data: Vec<u8>,
}

impl RgbaBuffer {
    /// Returns `[r, g, b, a]` at `(x, y)`.
    pub fn pixel(&self, x: i32, y: i32) -> [u8; 4] {
        let i = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        [
            self.data[i],
            self.data[i + 1],
            self.data[i + 2],
            self.data[i + 3],
        ]
    }
}

/// Draw instructions for one QR code, snapped to whole device pixels (`QrCodeView::paint`).
#[derive(Debug, Clone, PartialEq)]
pub struct PaintPlan {
    pub device_pixel_ratio: f64,
    pub canvas_width_px: i32,
    pub canvas_height_px: i32,
    /// White square covering the code plus its 4-module quiet zone on all sides.
    pub background: DeviceRect,
    /// Contiguous horizontal runs of dark modules, painted black over `background`.
    pub dark_runs: Vec<DeviceRect>,
}

impl PaintPlan {
    /// Rasterizes the plan onto a transparent RGBA8888 canvas of
    /// `canvas_width_px × canvas_height_px`, matching `QrCodeView::paint` on a transparent image.
    pub fn rasterize(&self) -> RgbaBuffer {
        let w = self.canvas_width_px.max(0);
        let h = self.canvas_height_px.max(0);
        let mut data = vec![0u8; (w as usize) * (h as usize) * 4];
        fill_rect(&mut data, w, h, self.background, [255, 255, 255, 255]);
        for &run in &self.dark_runs {
            fill_rect(&mut data, w, h, run, [0, 0, 0, 255]);
        }
        RgbaBuffer {
            width: w,
            height: h,
            data,
        }
    }
}

fn fill_rect(data: &mut [u8], canvas_w: i32, canvas_h: i32, rect: DeviceRect, color: [u8; 4]) {
    let x0 = rect.x.clamp(0, canvas_w);
    let y0 = rect.y.clamp(0, canvas_h);
    let x1 = (rect.x.saturating_add(rect.width)).clamp(0, canvas_w);
    let y1 = (rect.y.saturating_add(rect.height)).clamp(0, canvas_h);
    for y in y0..y1 {
        let row = (y as usize) * (canvas_w as usize);
        for x in x0..x1 {
            let i = (row + (x as usize)) * 4;
            data[i..i + 4].copy_from_slice(&color);
        }
    }
}

/// Device pixels per module for a code of `modules` (quiet zone excluded) in a square of `side`
/// logical pixels at `device_pixel_ratio`: the most whole pixels that fit, at least 1 (`0` when
/// `modules <= 0`).
pub fn pixels_per_module(modules: i32, side: f64, device_pixel_ratio: f64) -> i32 {
    if modules <= 0 {
        return 0;
    }
    let total = modules + 2 * QUIET_ZONE;
    let dpr = if device_pixel_ratio.is_finite() && device_pixel_ratio > 0.0 {
        device_pixel_ratio
    } else {
        0.0
    };
    let clamped_side = if side.is_finite() { side.max(0.0) } else { 0.0 };
    // (A hair over the size counts: 2.5 * 1.2 is 2.9999… in floating point.)
    let pixels = (clamped_side * dpr + 1e-6).floor() as i32;
    1.max(pixels / total)
}

/// Renders `code` as an 8-bit grayscale picture: `scale` pixels per module with the 4-module quiet
/// zone around it, black (`0`) on white (`255`). Returns `None` for an invalid code or `scale < 1`.
pub fn picture(code: &Code, scale: i32) -> Option<QrPicture> {
    if code.size <= 0 || scale < 1 {
        return None;
    }
    let side = (code.size + 2 * QUIET_ZONE).checked_mul(scale)?;
    let count = (side as usize).checked_mul(side as usize)?;
    let mut pixels = vec![255u8; count];
    for y in 0..side {
        let row = y / scale - QUIET_ZONE;
        let line_offset = (y as usize) * (side as usize);
        for x in 0..side {
            if code.dark(x / scale - QUIET_ZONE, row) {
                pixels[line_offset + (x as usize)] = 0;
            }
        }
    }
    Some(QrPicture {
        width: side,
        height: side,
        pixels,
    })
}

/// Controller/layout model for displaying a single QR code (`brulion::qrview::QrCodeView`).
#[derive(Debug, Clone)]
pub struct QrCodeView {
    text: String,
    code: Option<Code>,
    width: f64,
    height: f64,
    device_pixel_ratio: f64,
    module_pixels: i32,
    events: Vec<ViewEvent>,
}

impl Default for QrCodeView {
    fn default() -> Self {
        Self::new()
    }
}

impl QrCodeView {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            code: None,
            width: 0.0,
            height: 0.0,
            device_pixel_ratio: 1.0,
            module_pixels: 0,
            events: Vec::new(),
        }
    }

    /// Drains all events emitted since the last call, in order.
    pub fn take_events(&mut self) -> Vec<ViewEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: &str) {
        if self.text == text {
            return;
        }
        self.text = text.to_owned();
        self.events.push(ViewEvent::TextChanged);
        self.code = encode(text);
        self.events.push(ViewEvent::CodeChanged);
        self.update_module_pixels();
        self.events.push(ViewEvent::RepaintRequested);
    }

    pub fn code(&self) -> Option<&Code> {
        self.code.as_ref()
    }

    /// Modules per side without the quiet zone (`21..=177`, or `0` when nothing is encoded).
    pub fn modules(&self) -> i32 {
        self.code.as_ref().map_or(0, |c| c.size)
    }

    /// QR version (`1..=40`, or `0` when nothing is encoded).
    pub fn version(&self) -> i32 {
        self.code.as_ref().map_or(0, |c| c.version)
    }

    /// Device pixels per module as drawn (`0` when nothing is drawn).
    pub fn module_pixels(&self) -> i32 {
        self.module_pixels
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn set_size(&mut self, width: f64, height: f64) {
        self.width = width;
        self.height = height;
        self.update_module_pixels();
    }

    pub fn device_pixel_ratio(&self) -> f64 {
        self.device_pixel_ratio
    }

    pub fn set_device_pixel_ratio(&mut self, ratio: f64) {
        let ratio = if ratio.is_finite() && ratio > 0.0 {
            ratio
        } else {
            1.0
        };
        if (self.device_pixel_ratio - ratio).abs() < f64::EPSILON {
            return;
        }
        self.device_pixel_ratio = ratio;
        self.update_module_pixels();
        self.events.push(ViewEvent::RepaintRequested);
    }

    /// Builds the device-pixel paint plan (white quiet-zone square + row-merged black module runs),
    /// matching `QrCodeView::paint`. Returns `None` when nothing is drawn.
    pub fn paint_plan(&self) -> Option<PaintPlan> {
        let code = self.code.as_ref()?;
        if code.size <= 0 || self.module_pixels <= 0 {
            return None;
        }
        let ratio = self.device_pixel_ratio;
        let canvas_w = (self.width.max(0.0) * ratio + 1e-6).floor() as i32;
        let canvas_h = (self.height.max(0.0) * ratio + 1e-6).floor() as i32;
        let side = (code.size + 2 * QUIET_ZONE) * self.module_pixels;
        let left = 0.max((canvas_w - side) / 2);
        let top = 0.max((canvas_h - side) / 2);
        let origin = QUIET_ZONE * self.module_pixels;

        let mut dark_runs = Vec::new();
        for y in 0..code.size {
            let row_top = top + origin + y * self.module_pixels;
            let mut x = 0;
            while x < code.size {
                if !code.dark(x, y) {
                    x += 1;
                    continue;
                }
                let mut end = x + 1;
                while end < code.size && code.dark(end, y) {
                    end += 1;
                }
                dark_runs.push(DeviceRect {
                    x: left + origin + x * self.module_pixels,
                    y: row_top,
                    width: (end - x) * self.module_pixels,
                    height: self.module_pixels,
                });
                x = end;
            }
        }

        Some(PaintPlan {
            device_pixel_ratio: ratio,
            canvas_width_px: canvas_w,
            canvas_height_px: canvas_h,
            background: DeviceRect {
                x: left,
                y: top,
                width: side,
                height: side,
            },
            dark_runs,
        })
    }

    /// Paints the current QR code onto a transparent RGBA8888 canvas at the item's pixel size.
    pub fn paint_to_buffer(&self) -> Option<RgbaBuffer> {
        self.paint_plan().map(|plan| plan.rasterize())
    }

    fn update_module_pixels(&mut self) {
        let pixels = match &self.code {
            Some(code) if code.size > 0 => pixels_per_module(
                code.size,
                self.width.min(self.height),
                self.device_pixel_ratio,
            ),
            _ => 0,
        };
        if pixels == self.module_pixels {
            return;
        }
        self.module_pixels = pixels;
        self.events.push(ViewEvent::ModulePixelsChanged);
    }
}
