//! Glyph images: rasterized once, kept in the atlas for the frames after.

use std::collections::HashSet;
use std::sync::Arc;

use cosmic_text::{CacheKey, CacheKeyFlags, Font, FontSystem, SwashImage};
use swash::scale::ScaleContext;

use super::atlas::Atlas;
use super::{GlyphQuad, LOG};
use crate::render::Gpu;

pub struct Glyphs {
    atlas: Atlas,
    /// Glyphs with nothing to draw (spaces) or no image at all: the atlas keeps no slot
    /// for them, and without this they were rasterized again every frame.
    blank: HashSet<CacheKey>,
    scale: ScaleContext,
}

impl Glyphs {
    pub fn new() -> Self {
        Self {
            atlas: Atlas::new(),
            blank: HashSet::new(),
            scale: ScaleContext::new(),
        }
    }

    pub fn release(&mut self) {
        self.atlas.release();
    }

    pub fn upload(
        &mut self,
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> Option<wgpu::BindGroup> {
        self.atlas.upload(gpu, layout, sampler)
    }

    /// Rasterizes what the atlas lacks and points each quad at its glyph. Returns how many
    /// glyphs it rasterized.
    pub fn place(&mut self, quads: &mut [GlyphQuad], fonts: &mut FontSystem) -> usize {
        self.atlas.begin_frame();
        let mut missing = Vec::new();
        for quad in quads.iter() {
            if !self.atlas.touch(quad.key)
                && !self.blank.contains(&quad.key)
                && !missing.contains(&quad.key)
            {
                missing.push(quad.key);
            }
        }
        // Rasterized on the workers, then placed in order: the atlas is laid out as if
        // they had come one by one.
        let mut rebuilt = false;
        for (key, image) in rasterize(&missing, fonts, &mut self.scale) {
            // A rebuild has placed the rest of them too.
            if self.atlas.touch(key) {
                continue;
            }
            match image.filter(has_pixels) {
                None => {
                    self.blank.insert(key);
                }
                Some(image) => {
                    if !self.atlas.insert(key, &image) && !rebuilt {
                        self.rebuild(quads, fonts);
                        rebuilt = true;
                    }
                }
            }
        }
        for quad in quads.iter_mut() {
            if let Some(slot) = self.atlas.get(quad.key) {
                slot.fill(quad);
            }
        }
        missing.len()
    }

    /// Lays the atlas out afresh with this frame's glyphs alone: no room was left between
    /// them.
    fn rebuild(&mut self, quads: &[GlyphQuad], fonts: &mut FontSystem) {
        self.atlas.clear();
        let mut seen = HashSet::with_capacity(quads.len());
        let keys: Vec<CacheKey> = quads
            .iter()
            .map(|quad| quad.key)
            .filter(|key| !self.blank.contains(key) && seen.insert(*key))
            .collect();
        for (key, image) in rasterize(&keys, fonts, &mut self.scale) {
            if let Some(image) = image.filter(has_pixels) {
                self.atlas.insert(key, &image);
            }
        }
    }
}

fn has_pixels(image: &SwashImage) -> bool {
    image.placement.width > 0 && image.placement.height > 0
}

/// Each key's glyph image, on the CPU pool when there are enough to share out.
pub(super) fn rasterize(
    keys: &[CacheKey],
    fonts: &mut FontSystem,
    scale: &mut ScaleContext,
) -> Vec<(CacheKey, Option<SwashImage>)> {
    use rayon::prelude::*;
    const WORTH_SHARING: usize = 8;
    let jobs: Vec<(CacheKey, Option<Arc<Font>>)> = keys
        .iter()
        .map(|&key| {
            let font = fonts.get_font(key.font_id, key.font_weight);
            if font.is_none() {
                log::warn!(target: LOG, "找不到字型 {:?}", key.font_id);
            }
            (key, font)
        })
        .collect();
    let draw = |scale: &mut ScaleContext, (key, font): (CacheKey, Option<Arc<Font>>)| {
        (
            key,
            font.and_then(|font| rasterize_glyph(&font, scale, key)),
        )
    };
    if jobs.len() < WORTH_SHARING {
        jobs.into_iter().map(|job| draw(scale, job)).collect()
    } else {
        jobs.into_par_iter()
            .map_init(ScaleContext::new, draw)
            .collect()
    }
}

/// cosmic-text's own rasterizer (swash.rs `swash_image`), with the font already looked up,
/// so it can run on any thread: the same pixels either way.
fn rasterize_glyph(font: &Font, context: &mut ScaleContext, key: CacheKey) -> Option<SwashImage> {
    use swash::scale::{Render, Source, StrikeWith};
    use swash::zeno::{Angle, Format, Transform, Vector};
    let wght = swash::Tag::from_be_bytes(*b"wght");
    let variable_width = font.as_swash().variations().find_by_tag(wght);
    let mut scaler = context
        .builder(font.as_swash())
        .size(f32::from_bits(key.font_size_bits))
        .hint(!key.flags.contains(CacheKeyFlags::DISABLE_HINTING));
    if let Some(variation) = variable_width {
        scaler = scaler.normalized_coords(font.as_swash().variations().normalized_coords([(
            wght,
            f32::from(key.font_weight.0).clamp(variation.min_value(), variation.max_value()),
        )]));
    }
    let mut scaler = scaler.build();
    let offset = if key.flags.contains(CacheKeyFlags::PIXEL_FONT) {
        Vector::new(key.x_bin.as_float().round(), key.y_bin.as_float().round())
    } else {
        Vector::new(key.x_bin.as_float(), key.y_bin.as_float())
    };
    Render::new(&[
        Source::ColorOutline(0),
        Source::ColorBitmap(StrikeWith::BestFit),
        Source::Outline,
    ])
    .format(Format::Alpha)
    .offset(offset)
    .transform(
        key.flags
            .contains(CacheKeyFlags::FAKE_ITALIC)
            .then(|| Transform::skew(Angle::from_degrees(14.0), Angle::from_degrees(0.0))),
    )
    .render(&mut scaler, key.glyph_id)
}
