//! What a widget is drawn with: colours, boxes, their borders and shadows, strokes.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    pub const fn rgba_u8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = (self.x + self.w).min(other.x + other.w);
        let y1 = (self.y + self.h).min(other.y + other.h);
        let w = x1 - x0;
        let h = y1 - y0;
        if w > 0.0 && h > 0.0 {
            Some(Self { x: x0, y: y0, w, h })
        } else {
            None
        }
    }

    /// Its `[x, y, w, h]` in physical pixels.
    pub(super) fn to_px(self, scale: f32) -> [f32; 4] {
        [
            self.x * scale,
            self.y * scale,
            self.w * scale,
            self.h * scale,
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

#[derive(Clone, Copy, Debug)]
pub struct QuadStyle {
    pub fill: Color,
    pub fill_end: Color,
    pub gradient_deg: f32,
    pub radii: [f32; 4],
    pub border_width: f32,
    pub border_color: Color,
    pub shadow: Option<Shadow>,
}

impl Default for QuadStyle {
    fn default() -> Self {
        Self {
            fill: Color::TRANSPARENT,
            fill_end: Color::TRANSPARENT,
            gradient_deg: 180.0,
            radii: [0.0; 4],
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
            shadow: None,
        }
    }
}

impl QuadStyle {
    pub fn solid(fill: Color) -> Self {
        Self {
            fill,
            fill_end: fill,
            ..Self::default()
        }
    }

    pub fn radii(mut self, tl: f32, tr: f32, br: f32, bl: f32) -> Self {
        self.radii = [tl, tr, br, bl];
        self
    }

    pub fn radius(self, radius: f32) -> Self {
        self.radii(radius, radius, radius, radius)
    }

    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.border_width = width;
        self.border_color = color;
        self
    }

    pub fn gradient(mut self, end: Color, degrees: f32) -> Self {
        self.fill_end = end;
        self.gradient_deg = degrees;
        self
    }

    pub fn shadow(mut self, offset_x: f32, offset_y: f32, blur: f32, color: Color) -> Self {
        self.shadow = Some(Shadow {
            offset_x,
            offset_y,
            blur,
            spread: 0.0,
            color,
        });
        self
    }
}

/// SVG's `stroke-linecap`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineCap {
    #[default]
    Butt,
    Round,
}

/// A line's stroke, as SVG's `stroke`, `stroke-width`, `stroke-dasharray` (two values)
/// and `stroke-linecap` give it. Logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineStyle {
    pub color: Color,
    pub width: f32,
    /// Dash and gap; None is a solid line.
    pub dash: Option<(f32, f32)>,
    pub cap: LineCap,
}

impl LineStyle {
    pub fn solid(color: Color, width: f32) -> Self {
        Self {
            color,
            width,
            dash: None,
            cap: LineCap::Butt,
        }
    }

    pub fn dashed(mut self, dash: f32, gap: f32) -> Self {
        self.dash = Some((dash, gap));
        self
    }

    pub fn cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }
}

pub fn fit_radii(w: f32, h: f32, radii: [f32; 4]) -> [f32; 4] {
    let radii = radii.map(|radius| {
        if radius.is_finite() {
            radius.max(0.0)
        } else {
            0.0
        }
    });
    if w <= 0.0 || h <= 0.0 {
        return [0.0; 4];
    }
    let limits = [
        radii[0] + radii[1],
        radii[2] + radii[3],
        radii[0] + radii[3],
        radii[1] + radii[2],
    ];
    let sides = [w, w, h, h];
    let mut scale = 1.0f32;
    for (sum, side) in limits.into_iter().zip(sides) {
        if sum > side && side > 0.0 {
            scale = scale.min(side / sum);
        }
    }
    radii.map(|radius| radius * scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_and_intersect() {
        let rect = Rect::new(1.0, 2.0, 3.0, 4.0);
        assert!(rect.contains(1.0, 2.0));
        assert!(!rect.contains(4.0, 2.0));
        assert!(!rect.contains(1.0, 6.0));
        assert_eq!(
            rect.intersect(Rect::new(3.0, 4.0, 10.0, 10.0)),
            Some(Rect::new(3.0, 4.0, 1.0, 2.0))
        );
        assert!(rect.intersect(Rect::new(10.0, 10.0, 1.0, 1.0)).is_none());
    }
}
