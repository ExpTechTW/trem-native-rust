//! Shaping (cosmic-text) and an 8-bit glyph atlas.
//!
//! The fonts are the app's own ([`FontConfig`]): a sans family, then a fallback family,
//! matching a CSS stack. TREM-Lite's are Manrope then Noto Sans TC. Their name tables
//! use the default instance ("Manrope ExtraLight", "Noto Sans TC Thin"), so that is
//! what fontdb queries. System fonts are opened only after a shaped run still has a
//! missing glyph.
//!
//! Requested weights are clamped to [`FontConfig::weights`] before shaping: for
//! TREM-Lite 200..=800. Outside that range Manrope's `wght` axis does not match, and
//! cosmic-text would pick Noto (whose OS/2 weight is 100) for Latin as well. Swash still
//! clamps each face to its own axis, so CJK follows the same weight as Latin inside
//! 200..=800.

mod atlas;
mod cache;
mod fonts;
mod glyphs;
mod layout;
mod quads;
mod shaper;
mod system_fonts;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use super::gpu::Gpu;
use cache::{Fit, LayoutCache, LayoutKey};
use glyphs::Glyphs;
use shaper::Shaper;

pub use fonts::{FontConfig, FontFamily, FontMetrics};
pub use layout::{HAlign, TextLayout, TextStyle, VAlign};
pub use quads::{append_glyph_quads, GlyphDraw, GlyphQuad};
pub use system_fonts::prefetch_system_fonts;

/// The target of every line logged here: a log filter names this module, not its parts.
const LOG: &str = module_path!();

pub struct TextEngine {
    shaper: Shaper,
    cache: LayoutCache,
    glyphs: Glyphs,
}

impl TextEngine {
    pub fn new(config: &FontConfig) -> Self {
        prefetch_system_fonts();
        Self {
            shaper: Shaper::new(config),
            cache: LayoutCache::default(),
            glyphs: Glyphs::new(),
        }
    }

    /// The sans family's vertical metrics, as the [`FontConfig`] gave them.
    pub fn metrics(&self) -> &FontMetrics {
        &self.shaper.metrics
    }

    pub fn measure(&mut self, text: &str, style: &TextStyle) -> f32 {
        self.layout_single(text, style).width
    }

    pub fn layout_single(&mut self, text: &str, style: &TextStyle) -> Arc<TextLayout> {
        let key = self.key(text, style, Fit::OneLine);
        if let Some(hit) = self.cache.get(&key) {
            return hit;
        }
        let layout = self.shaper.shape(text, style, None);
        self.cache.insert(&key, layout)
    }

    pub fn layout_wrap(
        &mut self,
        text: &str,
        max_width: f32,
        style: &TextStyle,
    ) -> Arc<TextLayout> {
        let width = finite_width(max_width);
        let key = self.key(text, style, Fit::Wrap(width.to_bits()));
        if let Some(hit) = self.cache.get(&key) {
            return hit;
        }
        let layout = self.shaper.shape(text, style, Some(width));
        self.cache.insert(&key, layout)
    }

    pub fn layout_truncate(
        &mut self,
        text: &str,
        max_width: f32,
        style: &TextStyle,
    ) -> Arc<TextLayout> {
        let width = finite_width(max_width);
        let key = self.key(text, style, Fit::Truncate(width.to_bits()));
        if let Some(hit) = self.cache.get(&key) {
            return hit;
        }
        let full = self.layout_single(text, style);
        let dots = self.layout_single("\u{2026}", style);
        self.cache
            .insert(&key, layout::truncate(&full, &dots, width))
    }

    fn key<'a>(&self, text: &'a str, style: &TextStyle, fit: Fit) -> LayoutKey<'a> {
        LayoutKey::new(
            text,
            style,
            self.shaper.weight(style),
            self.shaper.line_height(style),
            fit,
        )
    }

    pub fn release_atlas(&mut self) {
        self.glyphs.release();
    }

    /// Rasterizes the glyphs the atlas lacks, points each quad at its glyph, and uploads
    /// what changed.
    pub fn prepare_glyphs(
        &mut self,
        glyphs: &mut [GlyphQuad],
        gpu: &Gpu,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> Option<wgpu::BindGroup> {
        if !glyphs.is_empty() {
            self.glyphs.place(glyphs, &mut self.shaper.fonts);
        }
        self.glyphs.upload(gpu, layout, sampler)
    }
}

fn finite_width(width: f32) -> f32 {
    if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    }
}
