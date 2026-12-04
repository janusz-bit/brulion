//! The atlas (`src/atrament/scene/atlas.h`, docs/ATRAMENT.md "Text"): small bitmaps — glyphs,
//! colour glyphs, icons — packed into pages that every renderer reads. Kept in CPU memory; a GPU
//! renderer mirrors each page as a texture and uploads the regions marked dirty since its last
//! upload.
//!
//! Two kinds of page: Alpha (A8 coverage, for monochrome glyphs tinted when drawn) and Color
//! (premultiplied RGBA8). Tiles are found by a 64-bit key the caller makes. Pages are packed in
//! shelves; when the atlas is full a new page is added. Eviction: `collect_garbage()` drops tiles
//! not used for a number of frames and recycles pages left empty.

use std::cell::Cell;
use std::collections::HashMap;

use atrament_base::{Pixel, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AtlasKind {
    #[default]
    Alpha,
    Color,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AtlasTile {
    /// The index into Atlas::pages().
    pub page: u32,
    pub kind: AtlasKind,
    /// Position and size of the bitmap in its page, in texels.
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl AtlasTile {
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }
}

/// A bitmap to put into the atlas: A8 (`bytes_per_pixel` 1) or premultiplied RGBA8 (4).
#[derive(Clone, Debug)]
pub struct AtlasBitmap {
    pub width: i32,
    pub height: i32,
    pub bytes_per_pixel: i32,
    /// width × height × bytes_per_pixel, tightly packed
    pub pixels: Vec<u8>,
}

impl Default for AtlasBitmap {
    fn default() -> Self {
        AtlasBitmap {
            width: 0,
            height: 0,
            bytes_per_pixel: 1,
            pixels: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AtlasPage {
    pub kind: AtlasKind,
    pub width: i32,
    pub height: i32,
    /// width × height × (1 or 4)
    pub pixels: Vec<u8>,
    /// Grows with every change: a GPU mirror compares it with what it uploaded.
    pub revision: u64,
    /// The part changed since mark_clean() (empty when clean).
    pub dirty: Rect,
    /// The revision mark_clean() last saw: `dirty` covers every change after it. A mirror that
    /// uploaded an older revision uploads the whole page instead.
    pub clean_revision: u64,
}

impl AtlasPage {
    pub fn bytes_per_pixel(&self) -> usize {
        if self.kind == AtlasKind::Alpha { 1 } else { 4 }
    }
    pub fn row(&self, y: i32) -> &[u8] {
        let w = self.width as usize * self.bytes_per_pixel();
        &self.pixels[y as usize * w..(y as usize + 1) * w]
    }
    pub fn alpha(&self, x: i32, y: i32) -> u8 {
        self.pixels[y as usize * self.width as usize + x as usize]
    }
    pub fn color(&self, x: i32, y: i32) -> Pixel {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        let p = &self.pixels[i..i + 4];
        Pixel::new(p[0], p[1], p[2], p[3])
    }
}

/// One texel of empty space around every tile, so bilinear sampling never bleeds a neighbour in.
const PADDING: i32 = 1;

#[derive(Clone, Copy, Debug, Default)]
struct Shelf {
    y: i32,
    height: i32,
    /// The next free x.
    x: i32,
}

#[derive(Clone, Debug, Default)]
struct PageState {
    shelves: Vec<Shelf>,
    next_shelf_y: i32,
    live_tiles: i32,
}

#[derive(Debug)]
struct Entry {
    tile: AtlasTile,
    last_used: Cell<u64>,
}

#[derive(Debug)]
pub struct Atlas {
    page_size: i32,
    pages: Vec<AtlasPage>,
    states: Vec<PageState>,
    tiles: HashMap<u64, Entry>,
    frame: u64,
    evictions: u64,
}

impl Default for Atlas {
    fn default() -> Self {
        Atlas::new(1024)
    }
}

impl Atlas {
    pub fn new(page_size: i32) -> Self {
        Atlas {
            page_size: page_size.clamp(64, 8192),
            pages: Vec::new(),
            states: Vec::new(),
            tiles: HashMap::new(),
            frame: 0,
            evictions: 0,
        }
    }

    /// An atlas of pages made elsewhere (a frame read back from a file, a renderer's test): no
    /// tiles are known, nothing more is packed into these pages.
    pub fn with_pages(page_size: i32, pages: Vec<AtlasPage>) -> Self {
        let mut atlas = Atlas::new(page_size);
        atlas.states = pages
            .iter()
            .map(|p| PageState {
                next_shelf_y: p.height,
                ..Default::default()
            })
            .collect();
        atlas.pages = pages;
        atlas
    }

    pub fn find(&self, key: u64) -> Option<AtlasTile> {
        let e = self.tiles.get(&key)?;
        e.last_used.set(self.frame);
        Some(e.tile)
    }

    /// The tile for a key, made with `make` the first time (an empty bitmap gives an empty tile —
    /// e.g. a space — which is remembered too). `make` returns None when it cannot produce the
    /// bitmap; nothing is remembered then.
    pub fn get_or_insert(
        &mut self,
        key: u64,
        kind: AtlasKind,
        make: impl FnOnce() -> Option<AtlasBitmap>,
    ) -> Option<AtlasTile> {
        if let Some(found) = self.find(key) {
            return Some(found);
        }
        let bitmap = make()?;
        let mut tile = AtlasTile {
            kind,
            ..Default::default()
        };
        if bitmap.width > 0 && bitmap.height > 0 {
            let bpp = if kind == AtlasKind::Alpha { 1 } else { 4 };
            if bitmap.bytes_per_pixel != bpp
                || bitmap.pixels.len()
                    < bitmap.width as usize * bitmap.height as usize * bpp as usize
            {
                return None;
            }
            tile = self.allocate(kind, bitmap.width, bitmap.height)?;
            self.blit(&tile, &bitmap);
            self.states[tile.page as usize].live_tiles += 1;
        }
        self.tiles.insert(
            key,
            Entry {
                tile,
                last_used: Cell::new(self.frame),
            },
        );
        Some(tile)
    }

    pub fn pages(&self) -> &[AtlasPage] {
        &self.pages
    }

    pub fn mark_clean(&mut self, page: u32) {
        if let Some(p) = self.pages.get_mut(page as usize) {
            p.dirty = Rect::default();
            p.clean_revision = p.revision;
        }
    }

    /// Starts a new frame: tiles looked up from now on count as used in it.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
    }

    pub fn tile_count(&self) -> usize {
        self.tiles.len()
    }
    /// The frame begin_frame() last started.
    pub fn frame(&self) -> u64 {
        self.frame
    }
    /// How many collect_garbage() calls dropped a tile: a caller keeping tiles of its own looks
    /// them up again once this or the frame says they may be gone.
    pub fn evictions(&self) -> u64 {
        self.evictions
    }
    pub fn bytes(&self) -> usize {
        self.pages.iter().map(|p| p.pixels.len()).sum()
    }

    fn new_page(&self, kind: AtlasKind, width: i32, height: i32) -> AtlasPage {
        let mut page = AtlasPage {
            kind,
            width,
            height,
            ..Default::default()
        };
        page.pixels = vec![0; width as usize * height as usize * page.bytes_per_pixel()];
        page
    }

    fn allocate(&mut self, kind: AtlasKind, width: i32, height: i32) -> Option<AtlasTile> {
        if width + 2 * PADDING > self.page_size || height + 2 * PADDING > self.page_size {
            // Larger than a page: a page of its own, sized for it.
            let page = self.new_page(kind, width + 2 * PADDING, height + 2 * PADDING);
            let full = page.height;
            self.pages.push(page);
            self.states.push(PageState {
                next_shelf_y: full,
                ..Default::default()
            });
            return Some(AtlasTile {
                page: (self.pages.len() - 1) as u32,
                kind,
                x: PADDING,
                y: PADDING,
                width,
                height,
            });
        }
        for i in 0..self.pages.len() as u32 {
            if self.pages[i as usize].kind != kind {
                continue;
            }
            if let Some(tile) = self.allocate_in(i, width, height) {
                return Some(tile);
            }
        }
        let page = self.new_page(kind, self.page_size, self.page_size);
        self.pages.push(page);
        self.states.push(PageState::default());
        self.allocate_in((self.pages.len() - 1) as u32, width, height)
    }

    fn allocate_in(&mut self, page_index: u32, width: i32, height: i32) -> Option<AtlasTile> {
        let page = &self.pages[page_index as usize];
        let state = &mut self.states[page_index as usize];
        let w = width + 2 * PADDING;
        let h = height + 2 * PADDING;
        // The shelf that wastes the least height.
        let mut best: Option<usize> = None;
        for (i, shelf) in state.shelves.iter().enumerate() {
            if shelf.height >= h
                && shelf.x + w <= page.width
                && shelf.height <= h * 2
                && best.is_none_or(|b| shelf.height < state.shelves[b].height)
            {
                best = Some(i);
            }
        }
        let best = match best {
            Some(b) => b,
            None => {
                if state.next_shelf_y + h > page.height {
                    return None;
                }
                state.shelves.push(Shelf {
                    y: state.next_shelf_y,
                    height: h,
                    x: 0,
                });
                state.next_shelf_y += h;
                state.shelves.len() - 1
            }
        };
        let shelf = &mut state.shelves[best];
        let tile = AtlasTile {
            page: page_index,
            kind: page.kind,
            x: shelf.x + PADDING,
            y: shelf.y + PADDING,
            width,
            height,
        };
        shelf.x += w;
        Some(tile)
    }

    fn blit(&mut self, tile: &AtlasTile, bitmap: &AtlasBitmap) {
        let page = &mut self.pages[tile.page as usize];
        let bpp = page.bytes_per_pixel();
        let row_bytes = tile.width as usize * bpp;
        for y in 0..tile.height as usize {
            let dst = ((tile.y as usize + y) * page.width as usize + tile.x as usize) * bpp;
            let src = y * row_bytes;
            page.pixels[dst..dst + row_bytes].copy_from_slice(&bitmap.pixels[src..src + row_bytes]);
        }
        page.revision += 1;
        let r = Rect::from_xywh(
            (tile.x - PADDING) as f32,
            (tile.y - PADDING) as f32,
            (tile.width + 2 * PADDING) as f32,
            (tile.height + 2 * PADDING) as f32,
        );
        page.dirty = page.dirty.united(&r);
    }

    /// Drops tiles unused for `max_idle_frames` frames; their pages are repacked when they empty.
    pub fn collect_garbage(&mut self, max_idle_frames: u32) {
        let before = self.tiles.len();
        let frame = self.frame;
        let states = &mut self.states;
        self.tiles.retain(|_, e| {
            if frame - e.last_used.get() > max_idle_frames as u64 {
                let tile = &e.tile;
                if !tile.is_empty() && (tile.page as usize) < states.len() {
                    states[tile.page as usize].live_tiles -= 1;
                }
                false
            } else {
                true
            }
        });
        if self.tiles.len() != before {
            self.evictions += 1;
        }
        // A page left without tiles is cleared and packed again from the top.
        for (page, state) in self.pages.iter_mut().zip(self.states.iter_mut()) {
            if state.live_tiles == 0 && (state.next_shelf_y > 0 || !state.shelves.is_empty()) {
                let own_page = page.width != self.page_size || page.height != self.page_size;
                page.pixels.fill(0);
                state.shelves.clear();
                state.next_shelf_y = if own_page { page.height } else { 0 };
                if own_page {
                    // A page made for one large tile is not reused: free its memory.
                    page.pixels = Vec::new();
                    page.width = 0;
                    page.height = 0;
                }
                page.revision += 1;
                page.dirty = Rect::from_xywh(0.0, 0.0, page.width as f32, page.height as f32);
            }
        }
    }
}
