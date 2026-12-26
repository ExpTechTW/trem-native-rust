//! Text to glyphs: the font families, and the fonts added when one lacks a glyph.

use std::ops::RangeInclusive;
use std::sync::Arc;

use cosmic_text::fontdb::{Database, Source};
use cosmic_text::{
    Attrs, Buffer, Family, FeatureTag, FontFeatures, FontSystem, LayoutGlyph, Metrics, Shaping,
    Weight, Wrap,
};

use super::layout::{Glyph, TextLine};
use super::system_fonts::{system_faces, StackFallback, SystemFallback};
use super::{FontConfig, FontFamily, FontMetrics, TextLayout, TextStyle, LOG};

/// What mono text is shaped with. Families are named as fontdb names them.
pub(super) enum Mono {
    Family(&'static str),
    /// A stack with none of its names embedded: looked for among the system's fonts the
    /// first time mono text is shaped.
    Pending(&'static str),
    /// No mono family anywhere: the sans with tabular figures.
    TabularSans,
}

pub struct Shaper {
    pub(super) fonts: FontSystem,
    /// None when no face of the sans family loaded: no text at all.
    buffer: Option<Buffer>,
    /// The sans family as fontdb names it.
    sans: &'static str,
    pub(super) mono: Mono,
    pub(super) system: SystemFallback,
    weights: RangeInclusive<u16>,
    pub(super) metrics: FontMetrics,
    warned_missing: bool,
}

struct Shaped {
    layout: TextLayout,
    missing: bool,
}

impl Shaper {
    pub fn new(config: &FontConfig) -> Self {
        let mut db = Database::new();
        // The embedded bytes themselves, not a copy of them.
        for font in config.faces {
            db.load_font_source(Source::Binary(Arc::new(*font)));
        }
        let sans_faces = count_faces(&db, config.sans);
        let fallback_faces = count_faces(&db, config.fallback);
        let named =
            |needle: &str| leak_str(find_family(&db, needle).unwrap_or_else(|| needle.to_string()));
        let sans = named(config.sans);
        let fallback = named(config.fallback);
        let mono = match config.mono {
            None => Mono::Family(sans),
            Some(stack) => match stack_names(stack).find_map(|name| find_family(&db, name)) {
                Some(found) => Mono::Family(leak_str(found)),
                None => Mono::Pending(stack),
            },
        };
        log::info!(target: LOG, "嵌入字型：{sans}、{fallback}");
        db.set_sans_serif_family(sans);
        let mut fonts = FontSystem::new_with_locale_and_db_and_fallback(
            config.locale.to_string(),
            db,
            StackFallback::new(fallback),
        );
        let buffer = if sans_faces == 0 {
            log::error!(target: LOG, "嵌入字型無法載入，文字停用");
            None
        } else {
            Some(Buffer::new(&mut fonts, Metrics::new(16.0, 22.0)))
        };
        log::debug!(
            target: LOG,
            "{sans} faces {sans_faces}，{fallback} faces {fallback_faces}"
        );
        Self {
            fonts,
            buffer,
            sans,
            mono,
            system: SystemFallback::default(),
            weights: config.weights.clone(),
            metrics: config.metrics,
            warned_missing: false,
        }
    }

    /// The weight a style is shaped with.
    pub fn weight(&self, style: &TextStyle) -> u16 {
        style
            .weight
            .clamp(*self.weights.start(), *self.weights.end())
    }

    /// The line height a style is laid out with.
    pub fn line_height(&self, style: &TextStyle) -> f32 {
        if style.line_height > 0.0 {
            style.line_height
        } else {
            style.size * self.metrics.line_height
        }
    }

    /// Lays `text` out, wrapped at `width` if there is one. While a glyph is missing, the
    /// system's fonts are added until one has it.
    pub fn shape(&mut self, text: &str, style: &TextStyle, width: Option<f32>) -> TextLayout {
        let family = self.family(style.family);
        let mut shaped = self.shape_once(text, style, family, width);
        while shaped.missing && self.system.load_next(&mut self.fonts) {
            shaped = self.shape_once(text, style, family, width);
        }
        if shaped.missing && !self.warned_missing {
            self.warned_missing = true;
            log::warn!(target: LOG, "嵌入字型與系統 fallback 仍缺字，缺的字會畫成 .notdef");
        }
        shaped.layout
    }

    /// The family's name, and whether its figures must be made tabular.
    fn family(&mut self, family: FontFamily) -> (&'static str, bool) {
        if family == FontFamily::Sans {
            return (self.sans, false);
        }
        if let Mono::Pending(stack) = self.mono {
            self.mono = self.find_mono(stack);
        }
        match self.mono {
            Mono::Family(name) => (name, false),
            _ => (self.sans, true),
        }
    }

    /// The first name of the mono stack the system has, its faces added to the database;
    /// else the sans, with tabular figures. Waits for the system scan if it is still
    /// running.
    fn find_mono(&mut self, stack: &str) -> Mono {
        let faces = system_faces();
        for name in stack_names(stack) {
            let mut found = faces
                .iter()
                .filter(|face| {
                    face.families
                        .iter()
                        .any(|(family, _)| family.eq_ignore_ascii_case(name))
                })
                .peekable();
            if found.peek().is_none() {
                continue;
            }
            let db = self.fonts.db_mut();
            for face in found {
                db.push_face_info(face.clone());
            }
            log::info!(target: LOG, "等寬字型：{name}");
            return Mono::Family(leak_str(name.to_string()));
        }
        log::info!(
            target: LOG,
            "系統沒有等寬字型（{stack}）：改用 {} 加 tnum",
            self.sans
        );
        Mono::TabularSans
    }

    fn shape_once(
        &mut self,
        text: &str,
        style: &TextStyle,
        (family, tabular): (&str, bool),
        width: Option<f32>,
    ) -> Shaped {
        let weight = Weight(self.weight(style));
        let metrics = Metrics::new(style.size, self.line_height(style).max(0.01));
        let buffer = match &mut self.buffer {
            Some(buffer) if style.size.is_finite() && style.size > 0.0 => buffer,
            _ => {
                return Shaped {
                    layout: TextLayout::empty(),
                    missing: false,
                }
            }
        };
        let mut features = FontFeatures::new();
        if style.tabular || tabular {
            features.enable(FeatureTag::new(b"tnum"));
        }
        let attrs = Attrs::new()
            .family(Family::Name(family))
            .weight(weight)
            .letter_spacing(style.letter_spacing / style.size)
            .font_features(features);
        let mut buffer = buffer.borrow_with(&mut self.fonts);
        buffer.set_metrics(metrics);
        buffer.set_wrap(match width {
            Some(_) => Wrap::WordOrGlyph,
            None => Wrap::None,
        });
        buffer.set_size(width, None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        let mut lines = Vec::new();
        let mut missing = false;
        let mut max_w = 0.0f32;
        for run in buffer.layout_runs() {
            missing = missing || line_missing(run.text, run.glyphs);
            max_w = max_w.max(run.line_w);
            lines.push(TextLine {
                glyphs: run.glyphs.iter().map(convert_glyph).collect(),
                width: run.line_w,
                baseline: run.line_y,
                top: run.line_top,
                height: run.line_height,
            });
        }
        let height = lines.last().map_or(0.0, |line| line.top + line.height);
        Shaped {
            layout: TextLayout {
                lines,
                width: max_w,
                height,
                truncated: false,
            },
            missing,
        }
    }
}

fn convert_glyph(glyph: &LayoutGlyph) -> Glyph {
    Glyph {
        font_id: glyph.font_id,
        glyph_id: glyph.glyph_id,
        font_size: glyph.font_size,
        weight: glyph.font_weight.0,
        x: glyph.x,
        y: glyph.y,
        w: glyph.w,
        x_offset: glyph.x_offset,
        y_offset: glyph.y_offset,
        start: glyph.start,
        end: glyph.end,
    }
}

fn line_missing(text: &str, glyphs: &[LayoutGlyph]) -> bool {
    glyphs.iter().any(|glyph| {
        glyph.glyph_id == 0
            && text
                .get(glyph.start..glyph.end)
                .is_some_and(|slice| slice.chars().any(|ch| !ch.is_whitespace()))
    })
}

fn leak_str(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// The names of a stack separated by commas, as CSS writes `font-family`.
fn stack_names(stack: &str) -> impl Iterator<Item = &str> {
    stack
        .split(',')
        .map(|name| name.trim().trim_matches('"'))
        .filter(|name| !name.is_empty())
}

fn find_family(db: &Database, needle: &str) -> Option<String> {
    db.faces().find_map(|face| {
        face.families
            .iter()
            .find(|(name, _)| name.contains(needle))
            .map(|(name, _)| name.clone())
    })
}

fn count_faces(db: &Database, needle: &str) -> usize {
    db.faces()
        .filter(|face| face.families.iter().any(|(name, _)| name.contains(needle)))
        .count()
}
