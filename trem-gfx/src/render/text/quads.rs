//! Where each glyph of a layout goes, in physical pixels.

use cosmic_text::{CacheKey, CacheKeyFlags, Weight};

use super::layout::{Glyph, HAlign, TextLayout, VAlign};

/// A glyph quad before the atlas UV is known. [`TextEngine::prepare_glyphs`] fills the
/// rest.
///
/// [`TextEngine::prepare_glyphs`]: super::TextEngine::prepare_glyphs
#[derive(Clone, Copy, Debug)]
pub struct GlyphQuad {
    pub key: CacheKey,
    pub pen_x: i32,
    pub pen_y: i32,
    pub color: [f32; 4],
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub uv: [f32; 4],
    pub visible: bool,
}

pub struct GlyphDraw<'a> {
    pub layout: &'a TextLayout,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub color: [f32; 4],
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub subpixel: bool,
    pub box_width: Option<f32>,
}

pub fn append_glyph_quads(draw: &GlyphDraw<'_>, out: &mut Vec<GlyphQuad>) {
    if !(draw.scale.is_finite() && draw.scale > 0.0) {
        return;
    }
    let layout = draw.layout;
    let first_baseline = layout
        .lines
        .first()
        .map(|line| line.baseline)
        .unwrap_or(0.0);
    for line in &layout.lines {
        let shift_x = match (draw.h_align, draw.box_width) {
            (HAlign::Left, _) => 0.0,
            (HAlign::Center, Some(box_w)) => (box_w - line.width) * 0.5,
            (HAlign::Center, None) => -line.width * 0.5,
            (HAlign::Right, Some(box_w)) => box_w - line.width,
            (HAlign::Right, None) => -line.width,
        };
        let baseline = match draw.v_align {
            VAlign::Top => draw.y + line.baseline,
            VAlign::Middle => draw.y - layout.height * 0.5 + line.baseline,
            VAlign::Baseline => draw.y + (line.baseline - first_baseline),
        };
        let origin_x = (draw.x + shift_x) * draw.scale;
        let origin_y = baseline * draw.scale;
        for glyph in &line.glyphs {
            let (key, pen_x, pen_y) =
                glyph_key(glyph, origin_x, origin_y, draw.scale, draw.subpixel);
            out.push(GlyphQuad {
                key,
                pen_x,
                pen_y,
                color: draw.color,
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                uv: [0.0; 4],
                visible: false,
            });
        }
    }
}

fn glyph_key(
    glyph: &Glyph,
    origin_x: f32,
    origin_y: f32,
    scale: f32,
    subpixel: bool,
) -> (CacheKey, i32, i32) {
    let x_off = glyph.font_size * glyph.x_offset;
    let y_off = glyph.font_size * glyph.y_offset;
    let mut px = (glyph.x + x_off).mul_add(scale, origin_x);
    // Match cosmic-text: hint Y to a whole pixel, keep X fractional unless asked not to.
    let py = (glyph.y - y_off).mul_add(scale, origin_y).trunc();
    if !subpixel {
        px = px.round();
    }
    CacheKey::new(
        glyph.font_id,
        glyph.glyph_id,
        glyph.font_size * scale,
        (px, py),
        Weight(glyph.weight),
        CacheKeyFlags::empty(),
    )
}
