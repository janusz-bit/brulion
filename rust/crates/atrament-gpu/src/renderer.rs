//! The GPU renderer on wgpu (`gpu/webgpurenderer.cpp` and `gpu/pagesync.h`): a `GpuFrame` drawn
//! in one render pass, one instanced draw per batch, with the shaders of `atrament.wgsl` — the
//! C++ renderers' own file, shared. Atlas pages are mirrored as textures (a page copied whole when
//! it is new, changed size or kind, or was cleaned by another renderer; else its dirty
//! rectangle), pictures get a texture once while they are shown.

use std::collections::HashMap;

use atrament_base::{Color, Pixel};
use atrament_scene::{Atlas, AtlasKind, AtlasPage, ImageData};

use crate::frame::{GPU_KINDS, GpuBatch, GpuFrame, GpuKind, GpuTexture};

/// The shaders: the C++ renderers' file (src/atrament/gpu/shaders/atrament.wgsl).
pub const SHADERS: &str = include_str!("../../../../src/atrament/gpu/shaders/atrament.wgsl");

/// Pictures not drawn for this many frames lose their textures.
const PICTURE_IDLE_FRAMES: u64 = 120;

/// A device and its queue.
#[derive(Debug, Clone)]
pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::AdapterInfo,
}

impl GpuContext {
    /// A device without a window, on whatever adapter wgpu finds (a GPU, or a software Vulkan
    /// such as lavapipe; `WGPU_BACKEND` and `WGPU_ADAPTER_NAME` choose); none when there is none.
    pub fn headless() -> Option<GpuContext> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
            &instance, None,
        ))
        .ok()?;
        Self::with_adapter(&adapter)
    }

    pub fn with_adapter(adapter: &wgpu::Adapter) -> Option<GpuContext> {
        pollster::block_on(Self::request(adapter))
    }

    /// The device of `adapter`, asked for without blocking (the web's adapters answer later):
    /// WebGL2's limits at the adapter's resolution, so every backend takes the same frames.
    pub async fn request(adapter: &wgpu::Adapter) -> Option<GpuContext> {
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("atrament"),
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .ok()?;
        Some(GpuContext {
            device,
            queue,
            adapter: adapter.get_info(),
        })
    }
}

/// A renderer's copy of one atlas page.
#[derive(Default)]
struct PageMirror {
    copied: bool,
    revision: u64,
    width: i32,
    height: i32,
    kind: Option<AtlasKind>,
    texture: Option<wgpu::Texture>,
    group: Option<wgpu::BindGroup>,
}

impl PageMirror {
    fn up_to_date(&self, page: &AtlasPage) -> bool {
        self.copied
            && self.revision == page.revision
            && self.width == page.width
            && self.height == page.height
    }
    fn needs_whole(&self, page: &AtlasPage) -> bool {
        !self.copied
            || self.width != page.width
            || self.height != page.height
            || self.kind != Some(page.kind)
            || self.revision < page.clean_revision
    }
}

struct PictureMirror {
    last_used: u64,
    group: Option<wgpu::BindGroup>,
}

/// What a frame took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderStats {
    pub batches: usize,
    pub instances: usize,
    pub uploaded_bytes: usize,
    pub textures: usize,
}

/// The page has its pixels (a page may be listed before its pixels are allocated).
fn complete(page: &AtlasPage) -> bool {
    page.width > 0
        && page.height > 0
        && page.pixels.len() >= page.width as usize * page.height as usize * page.bytes_per_pixel()
}

/// Draws frames into a target texture of one format.
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    pipelines: Vec<wgpu::RenderPipeline>,
    textured_layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    plain_group: wgpu::BindGroup,
    empty_alpha_group: wgpu::BindGroup,
    empty_color_group: wgpu::BindGroup,
    corners: wgpu::Buffer,
    instances: Option<wgpu::Buffer>,
    pages: [Vec<PageMirror>; 2],
    pictures: HashMap<u64, PictureMirror>,
    frame_number: u64,
    stats: RenderStats,
}

impl std::fmt::Debug for GpuRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuRenderer")
            .field("format", &self.format)
            .field("stats", &self.stats)
            .finish()
    }
}

impl GpuRenderer {
    /// A renderer for targets of `format` (RGBA8Unorm offscreen; the surface's format on screen).
    pub fn new(context: &GpuContext, format: wgpu::TextureFormat) -> GpuRenderer {
        let device = &context.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("atrament.wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADERS.into()),
        });
        // Group 0: the globals (binding 0) and, for sprites and images, a texture (binding 1).
        let globals_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(32),
            },
            count: None,
        };
        let texture_entry = wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let plain_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atrament plain"),
            entries: &[globals_entry],
        });
        let textured_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("atrament textured"),
            entries: &[globals_entry, texture_entry],
        });
        let pipeline_layout = |layout: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            })
        };
        let plain_pipeline_layout = pipeline_layout(&plain_layout);
        let textured_pipeline_layout = pipeline_layout(&textured_layout);
        // Premultiplied source-over.
        let over = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let corner_attribute = [wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        }];
        let pipelines = GpuKind::ALL
            .iter()
            .map(|kind| {
                // (Entry points in atrament.wgsl: the stem + Vertex / Fragment.)
                let info = kind.layout();
                let attributes: Vec<wgpu::VertexAttribute> = (0..info.vec4s)
                    .map(|i| wgpu::VertexAttribute {
                        format: wgpu::VertexFormat::Float32x4,
                        offset: i as u64 * 16,
                        shader_location: i + 1,
                    })
                    .collect();
                let vertex = format!("{}Vertex", info.name);
                let fragment = format!("{}Fragment", info.name);
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(&vertex),
                    layout: Some(if info.textured {
                        &textured_pipeline_layout
                    } else {
                        &plain_pipeline_layout
                    }),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some(&vertex),
                        compilation_options: Default::default(),
                        buffers: &[
                            Some(wgpu::VertexBufferLayout {
                                array_stride: 8,
                                step_mode: wgpu::VertexStepMode::Vertex,
                                attributes: &corner_attribute,
                            }),
                            Some(wgpu::VertexBufferLayout {
                                array_stride: info.stride as u64,
                                step_mode: wgpu::VertexStepMode::Instance,
                                attributes: &attributes,
                            }),
                        ],
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleStrip,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(&fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(wgpu::BlendState {
                                color: over,
                                alpha: over,
                            }),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .collect();
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atrament globals"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let plain_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &plain_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let corners = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atrament unit square"),
            size: 32,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let unit_square: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        context
            .queue
            .write_buffer(&corners, 0, bytemuck::cast_slice(&unit_square));
        let mut renderer = GpuRenderer {
            device: device.clone(),
            queue: context.queue.clone(),
            format,
            pipelines,
            textured_layout,
            globals,
            plain_group,
            empty_alpha_group: plain_group_placeholder(device),
            empty_color_group: plain_group_placeholder(device),
            corners,
            instances: None,
            pages: [Vec::new(), Vec::new()],
            pictures: HashMap::new(),
            frame_number: 0,
            stats: RenderStats::default(),
        };
        // Textures to sample where one could not be made: nothing to sample.
        let empty_alpha = renderer.texture(1, 1, wgpu::TextureFormat::R8Unorm);
        renderer.write(&empty_alpha, 0, 0, 1, 1, &[0], 1);
        renderer.empty_alpha_group = renderer.textured_group(&empty_alpha);
        let empty_color = renderer.texture(1, 1, wgpu::TextureFormat::Rgba8Unorm);
        renderer.write(&empty_color, 0, 0, 1, 1, &[0; 4], 4);
        renderer.empty_color_group = renderer.textured_group(&empty_color);
        renderer
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The last frame's numbers.
    pub fn stats(&self) -> RenderStats {
        self.stats
    }

    fn texture(&self, width: i32, height: i32, format: wgpu::TextureFormat) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: width.max(1) as u32,
                height: height.max(1) as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    fn textured_group(&self, texture: &wgpu::Texture) -> wgpu::BindGroup {
        let view = texture.create_view(&Default::default());
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.textured_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        })
    }

    /// `rows` of `bytes_per_row` from `data` into the texture at x, y.
    #[allow(clippy::too_many_arguments)]
    fn write(
        &self,
        texture: &wgpu::Texture,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        data: &[u8],
        bytes_per_row: usize,
    ) {
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: x as u32,
                    y: y as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row as u32),
                rows_per_image: Some(height as u32),
            },
            wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
        );
    }

    /// A new texture for the page (its size or kind changed, or another renderer cleaned it).
    fn upload_whole(&self, m: &mut PageMirror, page: &AtlasPage) -> usize {
        let format = if page.kind == AtlasKind::Alpha {
            wgpu::TextureFormat::R8Unorm
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let texture = self.texture(page.width, page.height, format);
        m.group = Some(self.textured_group(&texture));
        let uploaded = if complete(page) {
            self.write(
                &texture,
                0,
                0,
                page.width,
                page.height,
                &page.pixels,
                page.width as usize * page.bytes_per_pixel(),
            );
            page.pixels.len()
        } else {
            0
        };
        m.texture = Some(texture);
        uploaded
    }

    /// The page's dirty rectangle into its texture (rows of the page's stride).
    fn upload_dirty(&self, m: &PageMirror, page: &AtlasPage) -> usize {
        if !complete(page) {
            return 0;
        }
        let Some(texture) = &m.texture else {
            return 0;
        };
        let clamp_to = |v: f32, hi: i32| (v.floor() as i32).clamp(0, hi);
        let x = clamp_to(page.dirty.left(), page.width);
        let y = clamp_to(page.dirty.top(), page.height);
        let width = (page.dirty.right().ceil() as i32).clamp(x, page.width) - x;
        let height = (page.dirty.bottom().ceil() as i32).clamp(y, page.height) - y;
        if width <= 0 || height <= 0 {
            return 0;
        }
        let bpp = page.bytes_per_pixel();
        let start = (y as usize * page.width as usize + x as usize) * bpp;
        self.write(
            texture,
            x,
            y,
            width,
            height,
            &page.pixels[start..],
            page.width as usize * bpp,
        );
        width as usize * height as usize * bpp
    }

    /// Brings the mirrors of one atlas up to it, then marks its pages clean.
    fn sync(&mut self, which: usize, atlas: &mut Atlas) -> usize {
        let mut mirrors = std::mem::take(&mut self.pages[which]);
        let count = atlas.pages().len();
        if mirrors.len() < count {
            mirrors.resize_with(count, PageMirror::default);
        }
        let mut uploaded = 0;
        for (i, m) in mirrors.iter_mut().enumerate().take(count) {
            let page = &atlas.pages()[i];
            if m.up_to_date(page) {
                continue;
            }
            uploaded += if m.needs_whole(page) {
                self.upload_whole(m, page)
            } else {
                self.upload_dirty(m, page)
            };
            m.copied = true;
            m.revision = page.revision;
            m.width = page.width;
            m.height = page.height;
            m.kind = Some(page.kind);
            atlas.mark_clean(i as u32);
        }
        self.pages[which] = mirrors;
        uploaded
    }

    /// The frame's pictures given textures (once per picture), marked used; idle ones dropped.
    fn sync_pictures(&mut self, frame: &GpuFrame) -> usize {
        let mut uploaded = 0;
        for image in &frame.pictures {
            let made = self
                .pictures
                .get(&image.id)
                .is_some_and(|m| m.group.is_some());
            if !made && image.width > 0 && image.height > 0 {
                uploaded += image.pixels.len() * 4;
                let group = self.make_picture(image);
                self.pictures.insert(
                    image.id,
                    PictureMirror {
                        last_used: 0,
                        group: Some(group),
                    },
                );
            }
            if let Some(m) = self.pictures.get_mut(&image.id) {
                m.last_used = self.frame_number;
            }
        }
        let now = self.frame_number;
        self.pictures
            .retain(|_, m| now - m.last_used <= PICTURE_IDLE_FRAMES);
        uploaded
    }

    fn make_picture(&self, image: &ImageData) -> wgpu::BindGroup {
        let texture = self.texture(image.width, image.height, wgpu::TextureFormat::Rgba8Unorm);
        self.write(
            &texture,
            0,
            0,
            image.width,
            image.height,
            bytemuck::cast_slice::<Pixel, u8>(&image.pixels),
            image.width as usize * 4,
        );
        self.textured_group(&texture)
    }

    fn group_of(&self, batch: &GpuBatch) -> &wgpu::BindGroup {
        let found = match batch.texture {
            GpuTexture::None => return &self.plain_group,
            GpuTexture::Atlas(page) => self.pages[0]
                .get(page as usize)
                .and_then(|m| m.group.as_ref()),
            GpuTexture::PathAtlas(page) => self.pages[1]
                .get(page as usize)
                .and_then(|m| m.group.as_ref()),
            GpuTexture::Picture(id) => self.pictures.get(&id).and_then(|m| m.group.as_ref()),
        };
        // A texture that could not be made: nothing to sample.
        found.unwrap_or(if batch.kind == GpuKind::Sprite {
            &self.empty_alpha_group
        } else {
            &self.empty_color_group
        })
    }

    /// Draws `frame` into `target` (a view of a texture of this renderer's format, as large as
    /// the frame), cleared to `clear` first (premultiplied, as the CPU renderer's), everything
    /// times `opacity`. The atlases' pages it copies are marked clean.
    pub fn render(
        &mut self,
        frame: &GpuFrame,
        atlas: &mut Atlas,
        path_atlas: &mut Atlas,
        target: &wgpu::TextureView,
        clear: Color,
        opacity: f32,
    ) {
        self.frame_number += 1;
        let mut stats = RenderStats {
            uploaded_bytes: self.sync(0, atlas)
                + self.sync(1, path_atlas)
                + self.sync_pictures(frame),
            ..Default::default()
        };
        // The frame's globals (device pixels → clip space, the opacity) and instances.
        let w = frame.width.max(1) as f32;
        let h = frame.height.max(1) as f32;
        let values: [f32; 8] = [
            2.0 / w,
            -2.0 / h,
            -1.0,
            1.0,
            opacity.clamp(0.0, 1.0),
            0.0,
            0.0,
            0.0,
        ];
        self.queue
            .write_buffer(&self.globals, 0, bytemuck::cast_slice(&values));
        if !frame.instances.is_empty() {
            let needed = (frame.instances.len() as u64 + 3) & !3;
            if self.instances.as_ref().is_none_or(|b| b.size() < needed) {
                let size = needed.max(self.instances.as_ref().map_or(0, |b| b.size() * 2));
                self.instances = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("atrament instances"),
                    size,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
            }
            let mut bytes = frame.instances.clone();
            bytes.resize(needed as usize, 0);
            self.queue
                .write_buffer(self.instances.as_ref().expect("made above"), 0, &bytes);
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let a = clear.a.clamp(0.0, 1.0) as f64;
            let c = |v: f32| v.clamp(0.0, 1.0) as f64 * a;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("atrament frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: c(clear.r),
                            g: c(clear.g),
                            b: c(clear.b),
                            a,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_vertex_buffer(0, self.corners.slice(..));
            let mut current = GPU_KINDS;
            for batch in &frame.batches {
                let kind = batch.kind as usize;
                if kind != current {
                    current = kind;
                    pass.set_pipeline(&self.pipelines[kind]);
                }
                pass.set_bind_group(0, self.group_of(batch), &[]);
                let stride = batch.kind.layout().stride as u64;
                let start = batch.offset as u64;
                let instances = self
                    .instances
                    .as_ref()
                    .expect("a frame with batches has instances");
                pass.set_vertex_buffer(
                    1,
                    instances.slice(start..start + batch.count as u64 * stride),
                );
                pass.draw(0..4, 0..batch.count);
                stats.batches += 1;
                stats.instances += batch.count as usize;
            }
        }
        self.queue.submit([encoder.finish()]);
        stats.textures =
            self.pictures.len() + self.pages.iter().flatten().filter(|m| m.copied).count();
        self.stats = stats;
    }
}

/// A bind group to fill a field before the real one is made.
fn plain_group_placeholder(device: &wgpu::Device) -> wgpu::BindGroup {
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &[],
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &[],
    })
}

/// An offscreen target: frames drawn into a texture and read back (the headless checks).
#[derive(Debug)]
pub struct Offscreen {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl Offscreen {
    pub fn new(context: &GpuContext, width: i32, height: i32) -> Offscreen {
        let texture = context.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atrament offscreen"),
            size: wgpu::Extent3d {
                width: width.max(1) as u32,
                height: height.max(1) as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Offscreen {
            texture,
            view,
            width: width.max(1) as u32,
            height: height.max(1) as u32,
        }
    }

    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// The pixels drawn (premultiplied RGBA8, rows top to bottom).
    pub fn read(&self, context: &GpuContext) -> Vec<Pixel> {
        let row = (self.width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atrament readback"),
            size: row as u64 * self.height as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        context.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = context.device.poll(wgpu::PollType::wait_indefinitely());
        let Ok(data) = slice.get_mapped_range() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(self.width as usize * self.height as usize);
        for y in 0..self.height as usize {
            let line = &data[y * row as usize..y * row as usize + self.width as usize * 4];
            out.extend_from_slice(bytemuck::cast_slice::<u8, Pixel>(line));
        }
        out
    }
}
