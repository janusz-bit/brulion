//! Scenes as files ("ATSC", version 1): what the C++ oracle writes
//! (`rust/crates/atrament-raster/oracle/scenedump.h`) so that atrament-rs's renderers draw the very
//! scenes the C++ renderers drew — the golden harness's input, and a frame to look at when a
//! renderer goes wrong. Little-endian: width, height (i32), the clear colour (4 f32), the damage
//! (u8 present, 4 f32), the atlas pages (u32 count; each: u8 kind, i32 width, height, the dirty
//! rectangle's i32 x, y, w, h and its bytes — the rest of a page is zero), the pictures (u32 count;
//! each: i32 width, height, u32 pixel count, the bytes), the primitives (u32 count; each: u8 kind
//! (scene.h's variant index), its mask, its fields).

use std::sync::Arc;

use atrament_base::{Color, Corners, Edges, FillRule, Pixel, Point, Rect};

use crate::atlas::{Atlas, AtlasKind, AtlasPage, AtlasTile};
use crate::scene::{
    Background, BackgroundKind, ColorSprite, ContentMask, ImageData, MonochromeSprite,
    PathPrimitive, Picture, Quad, Scene, Shadow, Underline,
};

/// A scene read from a file, with what it needs to be drawn.
#[derive(Debug)]
pub struct SceneFile {
    pub width: i32,
    pub height: i32,
    pub clear: Color,
    pub damage: Option<Rect>,
    pub atlas: Atlas,
    pub scene: Scene,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

type Result<T> = std::result::Result<T, String>;

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&e| e <= self.bytes.len())
            .ok_or_else(|| format!("the file ends at {} (wanted {n} more bytes)", self.at))?;
        let s = &self.bytes[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().expect("4")))
    }
    fn rect(&mut self) -> Result<Rect> {
        Ok(Rect::from_xywh(
            self.f32()?,
            self.f32()?,
            self.f32()?,
            self.f32()?,
        ))
    }
    fn color(&mut self) -> Result<Color> {
        Ok(Color::new(
            self.f32()?,
            self.f32()?,
            self.f32()?,
            self.f32()?,
        ))
    }
    fn corners(&mut self) -> Result<Corners> {
        Ok(Corners::new(
            self.f32()?,
            self.f32()?,
            self.f32()?,
            self.f32()?,
        ))
    }
    fn edges(&mut self) -> Result<Edges> {
        Ok(Edges::new(
            self.f32()?,
            self.f32()?,
            self.f32()?,
            self.f32()?,
        ))
    }
    fn kind(&mut self) -> Result<AtlasKind> {
        match self.u8()? {
            0 => Ok(AtlasKind::Alpha),
            1 => Ok(AtlasKind::Color),
            k => Err(format!("atlas kind {k}")),
        }
    }
    fn tile(&mut self) -> Result<AtlasTile> {
        Ok(AtlasTile {
            page: self.u32()?,
            kind: self.kind()?,
            x: self.i32()?,
            y: self.i32()?,
            width: self.i32()?,
            height: self.i32()?,
        })
    }
    fn count(&mut self, limit: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        if n > limit {
            return Err(format!("a count of {n}"));
        }
        Ok(n)
    }
}

/// Reads a scene file; Err says where it is malformed.
pub fn read_scene_file(bytes: &[u8]) -> Result<SceneFile> {
    let mut r = Reader { bytes, at: 0 };
    if r.take(4)? != b"ATSC" {
        return Err("not a scene file".into());
    }
    let version = r.u32()?;
    if version != 1 {
        return Err(format!("version {version}"));
    }
    let width = r.i32()?;
    let height = r.i32()?;
    let clear = r.color()?;
    let has_damage = r.u8()? != 0;
    let damage_rect = r.rect()?;
    let damage = has_damage.then_some(damage_rect);
    const LIMIT: usize = 1 << 26;
    let mut pages = Vec::new();
    for _ in 0..r.count(4096)? {
        let kind = r.kind()?;
        let (w, h) = (r.i32()?, r.i32()?);
        let (dx, dy, dw, dh) = (r.i32()?, r.i32()?, r.i32()?, r.i32()?);
        if !(0..=16384).contains(&w)
            || !(0..=16384).contains(&h)
            || dx < 0
            || dy < 0
            || dw < 0
            || dh < 0
            || dx + dw > w
            || dy + dh > h
        {
            return Err(format!("a page of {w}×{h} dirty at {dx},{dy} {dw}×{dh}"));
        }
        let mut page = AtlasPage {
            kind,
            width: w,
            height: h,
            ..Default::default()
        };
        let bpp = page.bytes_per_pixel();
        page.pixels = vec![0; w as usize * h as usize * bpp];
        for y in dy..dy + dh {
            let row = r.take(dw as usize * bpp)?;
            let at = (y as usize * w as usize + dx as usize) * bpp;
            page.pixels[at..at + row.len()].copy_from_slice(row);
        }
        page.dirty = Rect::from_xywh(dx as f32, dy as f32, dw as f32, dh as f32);
        page.revision = 1;
        pages.push(page);
    }
    let mut images: Vec<Arc<ImageData>> = Vec::new();
    for _ in 0..r.count(4096)? {
        let (w, h) = (r.i32()?, r.i32()?);
        let n = r.count(LIMIT)?;
        let bytes = r.take(n * 4)?;
        let pixels: Vec<Pixel> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, a]| Pixel::new(r, g, b, a))
            .collect();
        // As the C++ wrote it: the pixel count may disagree with the size (a malformed picture).
        let mut image = ImageData::new(0, 0, Vec::new());
        let data = Arc::get_mut(&mut image).expect("a new image");
        data.width = w;
        data.height = h;
        data.pixels = pixels;
        images.push(image);
    }
    let mut scene = Scene::new();
    for _ in 0..r.count(LIMIT)? {
        let kind = r.u8()?;
        let mask = ContentMask::new(r.rect()?);
        match kind {
            0 => {
                let bounds = r.rect()?;
                let bkind = match r.u8()? {
                    0 => BackgroundKind::Solid,
                    1 => BackgroundKind::LinearGradient,
                    k => return Err(format!("background kind {k}")),
                };
                let background = Background {
                    kind: bkind,
                    color: r.color()?,
                    color2: r.color()?,
                    angle: r.f32()?,
                };
                scene.insert(Quad {
                    bounds,
                    mask,
                    background,
                    border_color: r.color()?,
                    border_widths: r.edges()?,
                    corner_radii: r.corners()?,
                });
            }
            1 => scene.insert(Shadow {
                bounds: r.rect()?,
                mask,
                corner_radii: r.corners()?,
                color: r.color()?,
                blur_radius: r.f32()?,
            }),
            2 => scene.insert(MonochromeSprite {
                bounds: r.rect()?,
                mask,
                color: r.color()?,
                tile: r.tile()?,
            }),
            3 => scene.insert(ColorSprite {
                bounds: r.rect()?,
                mask,
                tile: r.tile()?,
                opacity: r.f32()?,
                grayscale: r.u8()? != 0,
            }),
            4 => {
                let bounds = r.rect()?;
                let corner_radii = r.corners()?;
                let index = r.i32()?;
                let image = match index {
                    -1 => None,
                    i => Some(
                        images
                            .get(i as usize)
                            .ok_or_else(|| format!("picture {i}"))?
                            .clone(),
                    ),
                };
                scene.insert(Picture {
                    bounds,
                    mask,
                    corner_radii,
                    image,
                    source: r.rect()?,
                    opacity: r.f32()?,
                    grayscale: r.u8()? != 0,
                });
            }
            5 => {
                let color = r.color()?;
                let bounds = r.rect()?;
                let fill_rule = if r.u8()? == 0 {
                    FillRule::NonZero
                } else {
                    FillRule::EvenOdd
                };
                let mut points = Vec::new();
                for _ in 0..r.count(LIMIT)? {
                    points.push(Point {
                        x: r.f32()?,
                        y: r.f32()?,
                    });
                }
                let mut contour_ends = Vec::new();
                for _ in 0..r.count(LIMIT)? {
                    contour_ends.push(r.u32()?);
                }
                scene.insert(PathPrimitive {
                    mask,
                    color,
                    bounds,
                    points,
                    contour_ends,
                    fill_rule,
                });
            }
            6 => scene.insert(Underline {
                bounds: r.rect()?,
                mask,
                color: r.color()?,
                thickness: r.f32()?,
                wavy: r.u8()? != 0,
            }),
            k => return Err(format!("primitive kind {k}")),
        }
    }
    if r.at != bytes.len() {
        return Err(format!("{} bytes after the scene", bytes.len() - r.at));
    }
    Ok(SceneFile {
        width,
        height,
        clear,
        damage,
        atlas: Atlas::with_pages(1024, pages),
        scene,
    })
}
