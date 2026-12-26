//! What an app says about its fonts.

use std::ops::RangeInclusive;

/// The fonts a [`TextEngine`] shapes with, and what depends on them. The files are the
/// app's own: it embeds them and hands their bytes over.
///
/// [`TextEngine`]: super::TextEngine
#[derive(Clone, Debug)]
pub struct FontConfig {
    /// The font files, loaded in this order. The bytes themselves are used, not a copy.
    pub faces: &'static [&'static [u8]],
    /// The family text is shaped with: part of its name as the font's name table spells
    /// it ("Manrope" finds "Manrope ExtraLight"). Its faces must be among `faces`, or
    /// there is no text at all.
    pub sans: &'static str,
    /// The family tried first for what `sans` lacks (Han, symbols), before the system's.
    pub fallback: &'static str,
    /// The family [`FontFamily::Mono`] asks for, found as `sans` is; with none, mono
    /// text is shaped as sans.
    ///
    /// A list separated by commas, like a CSS stack ("SF Mono, Menlo"), is tried in
    /// order: first among `faces`, then, the first time mono text is shaped, among the
    /// system's fonts (scanned on their own thread, see [`prefetch_system_fonts`]), where
    /// the name must be a family's whole name. Only the faces of the family found are
    /// loaded. With none of them anywhere, mono text is shaped as sans with tabular
    /// figures.
    ///
    /// [`prefetch_system_fonts`]: super::prefetch_system_fonts
    pub mono: Option<&'static str>,
    /// Requested weights are clamped to these before shaping: the range the sans
    /// family's `wght` axis covers.
    pub weights: RangeInclusive<u16>,
    /// The sans family's vertical metrics.
    pub metrics: FontMetrics,
    /// The locale cosmic-text chooses fallback fonts by.
    pub locale: &'static str,
}

/// The sans family's vertical metrics, per em: where a browser would put a line of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    /// The ascent and descent a line box uses, rounded by the browser at each size.
    pub ascent: f32,
    pub descent: f32,
    /// The ascent of `line-height: normal` on a line with fallback glyphs (Han) in it.
    pub normal_ascent: f32,
    /// And the height of such a line.
    pub normal_line: f32,
    /// The line height of a [`TextStyle`](super::TextStyle) that sets none.
    pub line_height: f32,
}

impl FontMetrics {
    /// Where a line box starting at `top`, `line` high, puts its baseline: Blink rounds
    /// the font's ascent and descent, and shares what is left of the line above and
    /// below them.
    pub fn baseline(&self, top: f32, line: f32, size: f32) -> f32 {
        let ascent = (self.ascent * size).round();
        let descent = (self.descent * size).round();
        top + (line - ascent - descent) / 2.0 + ascent
    }
}

/// Which of the [`FontConfig`]'s families a run of text is shaped with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontFamily {
    #[default]
    Sans,
    Mono,
}
