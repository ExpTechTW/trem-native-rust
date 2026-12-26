//! A run of text laid out, and how it is asked for.

use super::FontFamily;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VAlign {
    Top,
    Middle,
    Baseline,
}

#[derive(Clone, Debug)]
pub struct TextStyle {
    pub family: FontFamily,
    pub size: f32,
    pub weight: u16,
    pub h_align: HAlign,
    pub v_align: VAlign,
    pub tabular: bool,
    pub letter_spacing: f32,
    pub line_height: f32,
    pub subpixel: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            family: FontFamily::Sans,
            size: 15.0,
            weight: 400,
            h_align: HAlign::Left,
            v_align: VAlign::Top,
            tabular: false,
            letter_spacing: 0.0,
            line_height: 0.0,
            subpixel: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Glyph {
    pub font_id: cosmic_text::fontdb::ID,
    pub glyph_id: u16,
    pub font_size: f32,
    pub weight: u16,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug)]
pub struct TextLine {
    pub glyphs: Vec<Glyph>,
    pub width: f32,
    pub baseline: f32,
    pub top: f32,
    pub height: f32,
}

#[derive(Clone, Debug)]
pub struct TextLayout {
    pub lines: Vec<TextLine>,
    pub width: f32,
    pub height: f32,
    pub truncated: bool,
}

impl TextLayout {
    pub fn empty() -> Self {
        Self {
            lines: Vec::new(),
            width: 0.0,
            height: 0.0,
            truncated: false,
        }
    }
}

/// The first line of `full` cut to `max_width` with an ellipsis, `dots`; all of it if it
/// fits.
pub fn truncate(full: &TextLayout, dots: &TextLayout, max_width: f32) -> TextLayout {
    let Some(line) = full.lines.first() else {
        return TextLayout::empty();
    };
    let (dot_glyphs, dot_w) = match dots.lines.first() {
        Some(line) => (line.glyphs.as_slice(), line.width),
        None => (&[][..], 0.0),
    };
    let right: Vec<f32> = line.glyphs.iter().map(|glyph| glyph.x + glyph.w).collect();
    let ends = cluster_ends(&line.glyphs);
    let Some(keep) = ellipsis_prefix(&right, &ends, dot_w, max_width) else {
        return TextLayout {
            lines: vec![line.clone()],
            width: line.width,
            height: full.height.max(line.height),
            truncated: false,
        };
    };
    let prefix = right[..keep].last().copied().unwrap_or(0.0);
    let mut glyphs = line.glyphs[..keep].to_vec();
    glyphs.extend(dot_glyphs.iter().cloned().map(|mut glyph| {
        glyph.x += prefix;
        glyph
    }));
    let width = prefix + dot_w;
    TextLayout {
        lines: vec![TextLine {
            glyphs,
            width,
            ..*line
        }],
        width,
        height: full.height.max(line.height),
        truncated: true,
    }
}

fn cluster_ends(glyphs: &[Glyph]) -> Vec<bool> {
    glyphs
        .iter()
        .enumerate()
        .map(|(index, glyph)| {
            glyphs
                .get(index + 1)
                .is_none_or(|next| next.start >= glyph.end)
        })
        .collect()
}

/// `None` when the line fits. `Some(n)` keeps the first `n` glyphs plus an ellipsis.
fn ellipsis_prefix(
    right: &[f32],
    cluster_end: &[bool],
    ellipsis_w: f32,
    max_w: f32,
) -> Option<usize> {
    let max_w = max_w + 0.01;
    if *right.last()? <= max_w {
        return None;
    }
    let mut keep = 0;
    for (index, (edge, ends)) in right.iter().zip(cluster_end).enumerate() {
        if !ends {
            continue;
        }
        if edge + ellipsis_w <= max_w {
            keep = index + 1;
        } else {
            break;
        }
    }
    Some(keep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipsis_prefix_cases() {
        assert_eq!(
            ellipsis_prefix(&[10.0, 20.0], &[true, true], 5.0, 20.0),
            None
        );
        assert_eq!(
            ellipsis_prefix(&[10.0, 20.0, 30.0], &[false, true, true], 5.0, 26.0),
            Some(2)
        );
        assert_eq!(ellipsis_prefix(&[10.0], &[true], 5.0, 4.0), Some(0));
    }
}
