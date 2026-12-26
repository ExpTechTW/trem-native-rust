//! Draws the basemap and an app's overlays. Holds no tile data of its own; every frame it
//! binds what `TileManager` has on the GPU and moves it with one uniform per draw.
//!
//! Here are the per-draw uniforms and the draws themselves, over the pipelines and the
//! buffers the overlays fill; which layers there are, and the order they go in, is the
//! app's ([`crate::map::Overlay`]).

mod dyn_buffer;
mod frame;
mod icon_batch;
mod paint;
mod pipelines;

use bytemuck::{Pod, Zeroable};

use super::gpu::Gpu;
use crate::map::scene::TownColors;
#[cfg(doc)]
use crate::map::scene::{DotInstance, OverlayLineVertex, ORIGIN};
use crate::map::tessellate::Span;
use crate::map::tiles::{TileId, TileManager, VectorGpu};
use pipelines::Pipelines;

pub use dyn_buffer::{DynBuffer, Range};
pub use frame::{Draw, MapFrame, TileSlots};
pub use icon_batch::IconBatch;
pub use paint::{lerp_zoom, rgb, with_alpha};

/// One uniform per draw. A frame uses about six per visible tile.
const MAX_DRAWS: usize = 768;
/// The town lookup is two squares of this side, one above the other: the fill's colour
/// by town code, then the towns whose outline is drawn.
const LOOKUP_SIDE: u32 = 32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    viewport: [f32; 2],
    dpr: f32,
    zoom: f32,
}

pub struct MapPass {
    format: wgpu::TextureFormat,
    pub shade_layout: wgpu::BindGroupLayout,
    group0: wgpu::BindGroup,
    group1: wgpu::BindGroup,
    globals: wgpu::Buffer,
    draws: wgpu::Buffer,
    draw_stride: u64,
    draw_data: Vec<u8>,
    draw_count: usize,
    lookup: wgpu::Texture,
    lookup_pixels: Vec<u8>,
    outline_pixels: Vec<u8>,
    pipelines: Pipelines,
}

impl MapPass {
    /// The pipelines for `format`, with `sprite` as the icons' texture.
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        sprite: &wgpu::Texture,
    ) -> Result<Self, String> {
        let pipelines = Pipelines::new(gpu, format)?;
        let globals = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("map-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: gpu.dynamic_usage(wgpu::BufferUsages::UNIFORM),
            mapped_at_creation: false,
        });
        let align = u64::from(gpu.device.limits().min_uniform_buffer_offset_alignment);
        let draw_stride = (std::mem::size_of::<Draw>() as u64).div_ceil(align) * align;
        let draws = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("map-draws"),
            size: draw_stride * MAX_DRAWS as u64,
            usage: gpu.dynamic_usage(wgpu::BufferUsages::UNIFORM),
            mapped_at_creation: false,
        });
        let lookup = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("town-colours"),
            size: wgpu::Extent3d {
                width: LOOKUP_SIDE,
                height: LOOKUP_SIDE * 2,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("map"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let group0 = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map-globals"),
            layout: &pipelines.globals_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &lookup.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(
                        &sprite.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let group1 = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("map-draw"),
            layout: &pipelines.draw_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &draws,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<Draw>() as u64),
                }),
            }],
        });
        Ok(Self {
            format,
            shade_layout: pipelines.shade_layout.clone(),
            group0,
            group1,
            globals,
            draws,
            draw_stride,
            draw_data: vec![0; (draw_stride * MAX_DRAWS as u64) as usize],
            draw_count: 0,
            lookup,
            lookup_pixels: vec![0; (LOOKUP_SIDE * LOOKUP_SIDE * 4) as usize],
            outline_pixels: vec![0; (LOOKUP_SIDE * LOOKUP_SIDE * 4) as usize],
            pipelines,
        })
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Colour the towns by code (`paintTowns`): a lookup texture the town fill samples.
    pub fn upload_towns(&mut self, gpu: &Gpu, towns: &TownColors) {
        self.lookup_pixels.fill(0);
        for (code, color) in towns {
            if *code >= LOOKUP_SIDE * LOOKUP_SIDE {
                continue;
            }
            let at = (*code * 4) as usize;
            let c = with_alpha(*color, 1.0);
            for (i, v) in c.iter().enumerate() {
                self.lookup_pixels[at + i] = (v * 255.0 + 0.5) as u8;
            }
        }
        self.write_lookup(gpu, 0, &self.lookup_pixels);
    }

    /// The towns whose outline [`Self::draw_tile_lines_coded`] draws, by code: the
    /// lookup's second square. Codes past the lookup are left out.
    pub fn upload_town_outlines(&mut self, gpu: &Gpu, codes: &[u32]) {
        self.outline_pixels.fill(0);
        for code in codes {
            if *code >= LOOKUP_SIDE * LOOKUP_SIDE {
                continue;
            }
            let at = (*code * 4) as usize;
            self.outline_pixels[at..at + 4].fill(255);
        }
        self.write_lookup(gpu, LOOKUP_SIDE, &self.outline_pixels);
    }

    /// One of the lookup's squares, from its row `y` down.
    fn write_lookup(&self, gpu: &Gpu, y: u32, pixels: &[u8]) {
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.lookup,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(LOOKUP_SIDE * 4),
                rows_per_image: Some(LOOKUP_SIDE),
            },
            wgpu::Extent3d {
                width: LOOKUP_SIDE,
                height: LOOKUP_SIDE,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Start a frame: its globals, and no draws yet.
    pub fn begin_frame(&mut self, gpu: &Gpu, frame: &MapFrame<'_>) {
        let camera = frame.camera;
        let width = (camera.width * frame.dpr) as f32;
        let height = (camera.height * frame.dpr) as f32;
        gpu.write_dynamic(
            &self.globals,
            bytemuck::bytes_of(&Globals {
                viewport: [width, height],
                dpr: frame.dpr as f32,
                zoom: camera.zoom as f32,
            }),
        );
        self.draw_count = 0;
    }

    /// A uniform slot for one draw this frame, by its offset. None past the frame's limit.
    pub fn slot(&mut self, draw: Draw) -> Option<u32> {
        if self.draw_count >= MAX_DRAWS {
            log::warn!(target: "map", "這一幀的繪製數超過上限，略過多的部分");
            return None;
        }
        let offset = self.draw_count as u64 * self.draw_stride;
        let at = offset as usize;
        let bytes = bytemuck::bytes_of(&draw);
        self.draw_data[at..at + bytes.len()].copy_from_slice(bytes);
        self.draw_count += 1;
        Some(offset as u32)
    }

    /// Write every draw's uniforms at once, once the frame's slots are taken.
    pub fn write_draws(&self, gpu: &Gpu) {
        let used = self.draw_count * self.draw_stride as usize;
        if used > 0 {
            gpu.write_dynamic(&self.draws, &self.draw_data[..used]);
        }
    }

    /// The frame's render pass, cleared to `clear`.
    pub fn begin_pass<'e>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        clear: wgpu::Color,
    ) -> wgpu::RenderPass<'e> {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("map"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.group0, &[]);
        pass
    }

    /// One fill layer of the vector tiles: `span` picks the part of each mesh, `pick` its
    /// slot.
    pub fn draw_tile_fills(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        tiles: &TileManager,
        slots: &[TileSlots],
        pick: fn(&TileSlots) -> Option<u32>,
        span: fn(&VectorGpu) -> Span,
    ) {
        pass.set_pipeline(&self.pipelines.fill_tile);
        for (tile, slot, span) in on_gpu(tiles, slots, pick, span) {
            if let (Some(vb), Some(ib)) = (&tile.fill_vb, &tile.fill_ib) {
                self.draw_mesh(pass, slot, &[vb], ib, span);
            }
        }
    }

    /// One line layer of the vector tiles, as [`Self::draw_tile_fills`].
    pub fn draw_tile_lines(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        tiles: &TileManager,
        slots: &[TileSlots],
        pick: fn(&TileSlots) -> Option<u32>,
        span: fn(&VectorGpu) -> Span,
    ) {
        pass.set_pipeline(&self.pipelines.line_tile);
        for (tile, slot, span) in on_gpu(tiles, slots, pick, span) {
            if let (Some(vb), Some(ib)) = (&tile.line_vb, &tile.line_ib) {
                self.draw_mesh(pass, slot, &[vb], ib, span);
            }
        }
    }

    /// A line layer of the vector tiles drawn only on the towns
    /// [`Self::upload_town_outlines`] chose, as a line layer whose width is a `case` on
    /// the town's code. Needs the tiles' codes ([`TileManager::keep_line_codes`]); a
    /// tile without them draws nothing.
    pub fn draw_tile_lines_coded(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        tiles: &TileManager,
        slots: &[TileSlots],
        pick: fn(&TileSlots) -> Option<u32>,
        span: fn(&VectorGpu) -> Span,
    ) {
        pass.set_pipeline(&self.pipelines.line_tile_coded);
        for (tile, slot, span) in on_gpu(tiles, slots, pick, span) {
            if let (Some(vb), Some(codes), Some(ib)) =
                (&tile.line_vb, &tile.line_code_vb, &tile.line_ib)
            {
                self.draw_mesh(pass, slot, &[vb, codes], ib, span);
            }
        }
    }

    fn draw_mesh(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        slot: u32,
        vertices: &[&wgpu::Buffer],
        indices: &wgpu::Buffer,
        span: Span,
    ) {
        pass.set_bind_group(1, &self.group1, &[slot]);
        for (at, buffer) in vertices.iter().enumerate() {
            pass.set_vertex_buffer(at as u32, buffer.slice(..));
        }
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(span.start..span.start + span.count, 0, 0..1);
    }

    /// The hillshade of each DEM tile.
    pub fn draw_shade(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        tiles: &TileManager,
        draws: impl IntoIterator<Item = (TileId, Option<u32>)>,
    ) {
        pass.set_pipeline(&self.pipelines.shade);
        for (id, slot) in draws {
            let (Some(tile), Some(slot)) = (tiles.dem_tile(id), slot) else {
                continue;
            };
            pass.set_bind_group(1, &self.group1, &[slot]);
            pass.set_bind_group(2, &tile.bind, &[]);
            pass.draw(0..6, 0..1);
        }
    }

    /// Overlay fills: triangles of `[f32; 2]` positions relative to [`ORIGIN`].
    pub fn draw_fills(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        vertices: &DynBuffer,
        indices: &DynBuffer,
        fills: impl IntoIterator<Item = (Range, Option<u32>)>,
    ) {
        self.draw_overlay(pass, &self.pipelines.fill_overlay, vertices, indices, fills);
    }

    /// Overlay lines: [`OverlayLineVertex`] strips, as `stroke_overlay` makes them.
    pub fn draw_lines(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        vertices: &DynBuffer,
        indices: &DynBuffer,
        lines: impl IntoIterator<Item = (Range, Option<u32>)>,
    ) {
        self.draw_overlay(pass, &self.pipelines.line_overlay, vertices, indices, lines);
    }

    fn draw_overlay(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
        vertices: &DynBuffer,
        indices: &DynBuffer,
        ranges: impl IntoIterator<Item = (Range, Option<u32>)>,
    ) {
        let (Some(vb), Some(ib)) = (vertices.buffer(), indices.buffer()) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_vertex_buffer(0, vb.slice(..));
        pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
        for (range, slot) in ranges {
            if let (Some(slot), true) = (slot, range.count > 0) {
                pass.set_bind_group(1, &self.group1, &[slot]);
                pass.draw_indexed(range.start..range.start + range.count, 0, 0..1);
            }
        }
    }

    /// Circles, one a [`DotInstance`].
    pub fn draw_dots(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        dots: &DynBuffer,
        ranges: impl IntoIterator<Item = (Range, Option<u32>)>,
    ) {
        let Some(buffer) = dots.buffer() else {
            return;
        };
        pass.set_pipeline(&self.pipelines.circle);
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (range, slot) in ranges {
            if let (Some(slot), true) = (slot, range.count > 0) {
                pass.set_bind_group(1, &self.group1, &[slot]);
                pass.draw(0..6, range.start..range.start + range.count);
            }
        }
    }

    /// Icons from the sprite, as an [`IconBatch`] wrote them.
    pub fn draw_icons(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        icons: &DynBuffer,
        range: Range,
        slot: Option<u32>,
    ) {
        let (Some(buffer), Some(slot)) = (icons.buffer(), slot) else {
            return;
        };
        if range.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipelines.icon);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.set_bind_group(1, &self.group1, &[slot]);
        pass.draw(0..6, range.start..range.start + range.count);
    }
}

/// The tiles of `slots` with something to draw in one layer: those on the GPU, with a
/// slot for it and a part of their mesh in it.
fn on_gpu<'t>(
    tiles: &'t TileManager,
    slots: &'t [TileSlots],
    pick: fn(&TileSlots) -> Option<u32>,
    span: fn(&VectorGpu) -> Span,
) -> impl Iterator<Item = (&'t VectorGpu, u32, Span)> {
    slots.iter().filter_map(move |draws| {
        let tile = tiles.vector_tile(draws.id)?;
        let slot = pick(draws)?;
        let span = span(tile);
        (span.count > 0).then_some((tile, slot, span))
    })
}
