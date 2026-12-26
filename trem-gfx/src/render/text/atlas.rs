//! The glyph atlas: one 8-bit texture, packed on the CPU and uploaded by the rows that
//! changed.

use std::collections::HashMap;
use std::ops::Range;

use cosmic_text::{CacheKey, SwashContent, SwashImage};

use super::GlyphQuad;
use crate::render::Gpu;

/// Width and height.
const SIZE: u32 = 2048;
/// Between two glyphs, so that neither bleeds into the other when sampled.
const PAD: u32 = 1;

pub struct Atlas {
    /// Empty until the first glyph, and again once released.
    pixels: Vec<u8>,
    shelves: Vec<Shelf>,
    /// The places of glyphs that were evicted.
    free: Vec<FreeRect>,
    /// Where the next shelf goes.
    shelf_y: u32,
    slots: HashMap<CacheKey, Slot>,
    frame: u64,
    /// The rows not uploaded yet.
    dirty: Option<Range<u32>>,
    texture: Option<(wgpu::Texture, wgpu::BindGroup)>,
}

struct Shelf {
    y: u32,
    h: u32,
    /// Where its next glyph goes.
    x: u32,
}

struct FreeRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Where a glyph is in the atlas, and where its image goes from the pen.
#[derive(Clone, Copy)]
pub struct Slot {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    left: i32,
    top: i32,
    /// The last frame that drew it.
    frame: u64,
}

impl Slot {
    pub fn fill(&self, quad: &mut GlyphQuad) {
        let size = SIZE as f32;
        quad.x = (quad.pen_x + self.left) as f32;
        quad.y = (quad.pen_y - self.top) as f32;
        quad.w = self.w as f32;
        quad.h = self.h as f32;
        quad.uv = [
            self.x as f32 / size,
            self.y as f32 / size,
            (self.x + self.w) as f32 / size,
            (self.y + self.h) as f32 / size,
        ];
        quad.visible = true;
    }
}

impl Atlas {
    pub fn new() -> Self {
        Self {
            pixels: Vec::new(),
            shelves: Vec::new(),
            free: Vec::new(),
            shelf_y: 0,
            slots: HashMap::new(),
            frame: 0,
            dirty: None,
            texture: None,
        }
    }

    /// Glyphs touched from here on are this frame's, and stay in it.
    pub fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        if self.pixels.is_empty() {
            self.pixels = vec![0; (SIZE * SIZE) as usize];
        }
    }

    /// Keeps a glyph for this frame; false when it is not here.
    pub fn touch(&mut self, key: CacheKey) -> bool {
        match self.slots.get_mut(&key) {
            Some(slot) => {
                slot.frame = self.frame;
                true
            }
            None => false,
        }
    }

    pub fn get(&self, key: CacheKey) -> Option<Slot> {
        self.slots.get(&key).copied()
    }

    /// Puts a glyph in, over the longest unused ones if it must. False when this frame's
    /// glyphs leave no room for it. One that can never go in is left out.
    pub fn insert(&mut self, key: CacheKey, image: &SwashImage) -> bool {
        let (w, h) = (image.placement.width, image.placement.height);
        if w > SIZE || h > SIZE {
            return true;
        }
        let (x, y) = loop {
            if let Some(place) = self.find_place(w, h) {
                break place;
            }
            if !self.evict_one() {
                return false;
            }
        };
        if self.blit(x, y, image) {
            let slot = Slot {
                x,
                y,
                w,
                h,
                left: image.placement.left,
                top: image.placement.top,
                frame: self.frame,
            };
            self.slots.insert(key, slot);
        }
        true
    }

    fn find_place(&mut self, w: u32, h: u32) -> Option<(u32, u32)> {
        if let Some(index) = self.free.iter().position(|rect| rect.w >= w && rect.h >= h) {
            let rect = self.free.swap_remove(index);
            let leftover = rect.w - w;
            if leftover > PAD {
                self.free.push(FreeRect {
                    x: rect.x + w + PAD,
                    y: rect.y,
                    w: leftover - PAD,
                    h: rect.h,
                });
            }
            return Some((rect.x, rect.y));
        }
        for shelf in &mut self.shelves {
            if shelf.h >= h && shelf.x + w <= SIZE {
                let x = shelf.x;
                shelf.x += w + PAD;
                return Some((x, shelf.y));
            }
        }
        if self.shelf_y + h > SIZE {
            return None;
        }
        let y = self.shelf_y;
        self.shelves.push(Shelf { y, h, x: w + PAD });
        self.shelf_y = y + h + PAD;
        Some((0, y))
    }

    /// Drops the glyph unused for longest; false when all of them are this frame's.
    fn evict_one(&mut self) -> bool {
        let oldest = self
            .slots
            .iter()
            .filter(|(_, slot)| slot.frame < self.frame)
            .min_by_key(|(_, slot)| slot.frame)
            .map(|(key, _)| *key);
        let Some(slot) = oldest.and_then(|key| self.slots.remove(&key)) else {
            return false;
        };
        self.free.push(FreeRect {
            x: slot.x,
            y: slot.y,
            w: slot.w,
            h: slot.h,
        });
        true
    }

    /// Copies an image's coverage in; false when it has fewer pixels than it says.
    fn blit(&mut self, x: u32, y: u32, image: &SwashImage) -> bool {
        let (cols, rows) = (
            image.placement.width as usize,
            image.placement.height as usize,
        );
        let channels = match image.content {
            SwashContent::Mask => 1,
            SwashContent::SubpixelMask => 3,
            SwashContent::Color => 4,
        };
        if image.data.len() < rows * cols * channels {
            return false;
        }
        for (row, src) in image
            .data
            .chunks_exact(cols * channels)
            .take(rows)
            .enumerate()
        {
            let start = (y as usize + row) * SIZE as usize + x as usize;
            let dst = &mut self.pixels[start..start + cols];
            match image.content {
                SwashContent::Mask => dst.copy_from_slice(src),
                SwashContent::SubpixelMask => {
                    for (dst, rgb) in dst.iter_mut().zip(src.chunks_exact(3)) {
                        let sum = u16::from(rgb[0]) + u16::from(rgb[1]) + u16::from(rgb[2]);
                        *dst = (sum / 3) as u8;
                    }
                }
                SwashContent::Color => {
                    for (dst, rgba) in dst.iter_mut().zip(src.chunks_exact(4)) {
                        *dst = rgba[3];
                    }
                }
            }
        }
        let bottom = y + image.placement.height;
        self.dirty = Some(match self.dirty.take() {
            Some(rows) => rows.start.min(y)..rows.end.max(bottom),
            None => y..bottom,
        });
        true
    }

    /// Takes every glyph out.
    pub fn clear(&mut self) {
        self.pixels.fill(0);
        self.shelves.clear();
        self.free.clear();
        self.shelf_y = 0;
        self.slots.clear();
        self.dirty = Some(0..SIZE);
    }

    /// Takes every glyph out and gives the memory back.
    pub fn release(&mut self) {
        self.pixels = Vec::new();
        self.clear();
        self.texture = None;
        self.dirty = None;
    }

    /// The texture with every glyph in it; None before the first.
    pub fn upload(
        &mut self,
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> Option<wgpu::BindGroup> {
        if self.pixels.is_empty() {
            return None;
        }
        let (texture, bind) = self
            .texture
            .get_or_insert_with(|| create_texture(gpu, layout, sampler));
        if let Some(rows) = self.dirty.take() {
            gpu.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: rows.start,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &self.pixels[(rows.start * SIZE) as usize..(rows.end * SIZE) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE),
                    rows_per_image: Some(rows.end - rows.start),
                },
                wgpu::Extent3d {
                    width: SIZE,
                    height: rows.end - rows.start,
                    depth_or_array_layers: 1,
                },
            );
        }
        Some(bind.clone())
    }
}

fn create_texture(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> (wgpu::Texture, wgpu::BindGroup) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glyph-atlas"),
        size: wgpu::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glyph-atlas"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (texture, bind)
}
