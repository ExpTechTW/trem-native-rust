//! What a frame records, and how it reaches the UI's pass.

use std::ops::Range;
use std::sync::Arc;

use super::clip;
use super::{fit_radii, Color, LineCap, LineStyle, QuadStyle, Rect, Shadow, Ui};
use crate::render::{
    append_glyph_quads, GlyphDraw, Gpu, HAlign, LineDesc, QuadDesc, TextLayout, TextStyle, VAlign,
};

#[derive(Clone, Copy, Debug)]
pub struct ImageId(pub u32);

/// One thing to draw, and the clip it was recorded in.
pub(super) struct DrawOp {
    clip: Option<Rect>,
    shape: Shape,
}

enum Shape {
    Quad {
        rect: Rect,
        style: QuadStyle,
    },
    Line {
        from: (f32, f32),
        to: (f32, f32),
        style: LineStyle,
        /// How far into the dash pattern `from` is.
        phase: f32,
    },
    Image {
        id: ImageId,
        rect: Rect,
        tint: Color,
    },
    Text(Text),
}

struct Text {
    layout: Arc<TextLayout>,
    x: f32,
    y: f32,
    color: Color,
    h_align: HAlign,
    v_align: VAlign,
    subpixel: bool,
    box_width: Option<f32>,
    /// Its glyphs among the frame's, once they are laid out.
    glyphs: Range<usize>,
}

const NO_SHADOW: Shadow = Shadow {
    offset_x: 0.0,
    offset_y: 0.0,
    blur: 0.0,
    spread: 0.0,
    color: Color::TRANSPARENT,
};

impl Ui {
    fn push(&mut self, shape: Shape) {
        let clip = self.clips.current();
        self.ops.push(DrawOp { clip, shape });
    }

    pub fn quad(&mut self, rect: Rect, style: &QuadStyle) {
        let style = *style;
        self.push(Shape::Quad { rect, style });
    }

    /// A straight line from `from` to `to`: an SVG `<line>`.
    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), style: &LineStyle) {
        self.polyline(&[from, to], style);
    }

    /// Lines through `points`, an SVG `<polyline>`: the dashes run on from one segment to
    /// the next. The joins are the caps' (round caps make round joins).
    pub fn polyline(&mut self, points: &[(f32, f32)], style: &LineStyle) {
        let mut phase = 0.0;
        for pair in points.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            self.push(Shape::Line {
                from,
                to,
                style: *style,
                phase,
            });
            phase += (to.0 - from.0).hypot(to.1 - from.1);
        }
    }

    pub fn image(&mut self, id: ImageId, rect: Rect, tint: Color) {
        self.push(Shape::Image { id, rect, tint });
    }

    pub fn upload_image(
        &mut self,
        gpu: &Gpu,
        data: &[u8],
        width: u32,
        height: u32,
    ) -> Option<ImageId> {
        self.pass.upload_rgba(gpu, width, height, data).map(ImageId)
    }

    pub fn text(&mut self, text: &str, x: f32, y: f32, color: Color, style: &TextStyle) {
        let layout = self.text.layout_single(text, style);
        self.push_text(layout, x, y, None, color, style);
    }

    pub fn text_truncated(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        color: Color,
        style: &TextStyle,
    ) {
        let layout = self.text.layout_truncate(text, max_width, style);
        self.push_text(layout, x, y, Some(max_width), color, style);
    }

    /// The height it takes.
    pub fn text_wrapped(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        color: Color,
        style: &TextStyle,
    ) -> f32 {
        let layout = self.text.layout_wrap(text, max_width, style);
        let height = layout.height;
        self.push_text(layout, x, y, Some(max_width), color, style);
        height
    }

    fn push_text(
        &mut self,
        layout: Arc<TextLayout>,
        x: f32,
        y: f32,
        box_width: Option<f32>,
        color: Color,
        style: &TextStyle,
    ) {
        self.push(Shape::Text(Text {
            layout,
            x,
            y,
            color,
            h_align: style.h_align,
            v_align: style.v_align,
            subpixel: style.subpixel,
            box_width,
            glyphs: 0..0,
        }));
    }

    pub fn measure(&mut self, text: &str, style: &TextStyle) -> f32 {
        self.text.measure(text, style)
    }

    pub fn push_clip(&mut self, rect: Rect) {
        self.clips.push(rect);
    }

    pub fn pop_clip(&mut self) {
        self.clips.pop();
    }

    /// Draw what was recorded. `clear` starts from a colour; None draws over what
    /// the map already put there.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        encoder: &mut wgpu::CommandEncoder,
        clear: Option<wgpu::Color>,
    ) {
        let scale = self.scale;
        let screen = [self.width * scale, self.height * scale];
        // Every glyph of the frame first: they are rasterized together, and where each is
        // in the atlas is known only after that.
        self.glyphs.clear();
        for op in &mut self.ops {
            if let Shape::Text(text) = &mut op.shape {
                let start = self.glyphs.len();
                append_glyph_quads(
                    &GlyphDraw {
                        layout: &text.layout,
                        x: text.x,
                        y: text.y,
                        scale,
                        color: text.color.to_array(),
                        h_align: text.h_align,
                        v_align: text.v_align,
                        subpixel: text.subpixel,
                        box_width: text.box_width,
                    },
                    &mut self.glyphs,
                );
                text.glyphs = start..self.glyphs.len();
            }
        }
        let bind = self.text.prepare_glyphs(
            &mut self.glyphs,
            gpu,
            self.pass.group1_layout(),
            self.pass.sampler(),
        );
        self.pass.begin_frame();
        for op in &self.ops {
            let clip = clip::to_px(op.clip, scale, screen);
            match &op.shape {
                Shape::Quad { rect, style } => {
                    let shadow = style.shadow.unwrap_or(NO_SHADOW);
                    self.pass.quad(&QuadDesc {
                        rect: rect.to_px(scale),
                        radii: fit_radii(rect.w, rect.h, style.radii).map(|radius| radius * scale),
                        color0: style.fill.to_array(),
                        color1: style.fill_end.to_array(),
                        angle: style.gradient_deg * std::f32::consts::PI / 180.0,
                        border_w: style.border_width * scale,
                        border: style.border_color.to_array(),
                        shadow: shadow.color.to_array(),
                        shadow_off: [shadow.offset_x * scale, shadow.offset_y * scale],
                        blur: shadow.blur * scale,
                        spread: shadow.spread * scale,
                        clip,
                    });
                }
                Shape::Line {
                    from,
                    to,
                    style,
                    phase,
                } => {
                    let (dash, gap) = style.dash.unwrap_or((0.0, 0.0));
                    self.pass.line(&LineDesc {
                        from: [from.0 * scale, from.1 * scale],
                        to: [to.0 * scale, to.1 * scale],
                        width: style.width * scale,
                        color: style.color.to_array(),
                        dash: [dash * scale, gap * scale],
                        phase: phase * scale,
                        round: style.cap == LineCap::Round,
                        clip,
                    });
                }
                Shape::Image { id, rect, tint } => {
                    self.pass
                        .image(id.0, rect.to_px(scale), tint.to_array(), clip);
                }
                Shape::Text(text) => {
                    for glyph in &self.glyphs[text.glyphs.clone()] {
                        if glyph.visible {
                            let dest = [glyph.x, glyph.y, glyph.w, glyph.h];
                            self.pass.glyph(dest, glyph.uv, glyph.color, clip);
                        }
                    }
                }
            }
        }
        self.pass
            .encode(gpu, view, encoder, clear, screen, bind.as_ref());
    }
}

#[cfg(all(test, feature = "testing", not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::render::{FontConfig, FontMetrics};

    /// A pixel-centred line covers its row whole and stops at its ends (butt caps); its
    /// dashes and gaps fall where `stroke-dasharray` puts them, running on round a
    /// polyline's corner; a clip cuts it.
    #[test]
    fn lines_are_solid_dashed_and_clipped() {
        let Some(gpu) = crate::testing::gpu() else {
            return;
        };
        const FONTS: FontConfig = FontConfig {
            faces: &[include_bytes!("../../testdata/fonts/Manrope.ttf")],
            sans: "Manrope",
            fallback: "Manrope",
            mono: None,
            weights: 200..=800,
            metrics: FontMetrics {
                ascent: 1.066,
                descent: 0.3,
                normal_ascent: 1.066,
                normal_line: 1.366,
                line_height: 1.35,
            },
            locale: "en",
        };
        let (w, h) = (40u32, 24u32);
        let format = crate::render::OFFSCREEN_FORMAT;
        let mut ui = Ui::new(&gpu, format, (w as f32, h as f32), 1.0, &FONTS).expect("a UI");
        let white = Color::rgba_u8(255, 255, 255, 255);
        let rgba = crate::render::render_rgba(&gpu, w, h, |view, encoder| {
            ui.begin();
            ui.line((2.0, 2.5), (38.0, 2.5), &LineStyle::solid(white, 1.0));
            ui.line(
                (2.0, 6.5),
                (38.0, 6.5),
                &LineStyle::solid(white, 1.0).dashed(3.0, 3.0),
            );
            // Down 4.5, then across: the second segment starts 1.5 into the gap.
            ui.polyline(
                &[(2.5, 10.0), (2.5, 14.5), (38.0, 14.5)],
                &LineStyle::solid(white, 1.0).dashed(3.0, 2.0),
            );
            ui.push_clip(Rect::new(0.0, 0.0, 20.0, h as f32));
            ui.line((2.0, 20.5), (38.0, 20.5), &LineStyle::solid(white, 1.0));
            ui.pop_clip();
            ui.end();
            ui.render(&gpu, view, encoder, Some(wgpu::Color::BLACK));
        })
        .expect("a frame");
        let red = |x: u32, y: u32| rgba[((y * w + x) * 4) as usize];
        let lit = |x, y| red(x, y) > 200;
        let dark = |x, y| red(x, y) < 40;
        // Solid: the row from its start to its end, nothing either side.
        assert!((2..38).all(|x| lit(x, 2)));
        assert!(dark(1, 2) && dark(38, 2) && dark(20, 1) && dark(20, 3));
        // Dashed 3 3 from x = 2: on 2–4, off 5–7, on 8–10.
        assert!([2, 3, 4, 8, 9, 10].iter().all(|x| lit(*x, 6)));
        assert!([5, 6, 7, 11, 12, 13].iter().all(|x| dark(*x, 6)));
        // Dashed 3 2 round the corner: down, a dash to 3 and a gap after; across, the
        // gap's last half pixel, a dash from x 3 to 6, a gap to 8, a dash again.
        assert!(lit(2, 11) && dark(2, 13));
        assert!(dark(2, 14) && lit(3, 14) && lit(5, 14) && dark(6, 14) && dark(7, 14));
        assert!(lit(8, 14));
        // The clip keeps the left half.
        assert!(lit(10, 20) && dark(25, 20));
    }
}
