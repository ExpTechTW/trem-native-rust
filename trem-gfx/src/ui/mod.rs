//! Immediate-mode UI in CSS logical pixels. The renderer multiplies by the DPI scale.

mod clip;
mod draw;
pub mod icons;
mod input;
mod style;
pub mod widgets;

use crate::render::{FontConfig, FontMetrics, GlyphQuad, Gpu, TextEngine, UiPass};
use clip::ClipStack;
use draw::DrawOp;

pub use draw::ImageId;
pub use input::{CursorKind, InputState, Interaction, WidgetId};
pub use style::{fit_radii, Color, LineCap, LineStyle, QuadStyle, Rect, Shadow};

pub struct Ui {
    pass: UiPass,
    text: TextEngine,
    width: f32,
    height: f32,
    scale: f32,
    ops: Vec<DrawOp>,
    clips: ClipStack,
    glyphs: Vec<GlyphQuad>,
    input: InputState,
}

impl Ui {
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        logical: (f32, f32),
        scale: f32,
        fonts: &FontConfig,
    ) -> Result<Self, String> {
        Ok(Self {
            pass: UiPass::new(gpu, format)?,
            text: TextEngine::new(fonts),
            width: logical.0,
            height: logical.1,
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            ops: Vec::new(),
            clips: ClipStack::default(),
            glyphs: Vec::new(),
            input: InputState::default(),
        })
    }

    pub fn resize(&mut self, logical: (f32, f32), scale: f32) {
        self.width = logical.0;
        self.height = logical.1;
        // The atlas stays: glyphs of the old scale age out, and two windows on screens of
        // different scale would otherwise throw it away every frame.
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale;
        }
    }

    pub fn recreate_pipelines(
        &mut self,
        gpu: &Gpu,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.pass.format == format {
            return Ok(());
        }
        self.pass = UiPass::new(gpu, format)?;
        Ok(())
    }

    pub fn release_atlas(&mut self) {
        self.text.release_atlas();
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    /// The sans family's vertical metrics: where its lines sit.
    pub fn metrics(&self) -> &FontMetrics {
        self.text.metrics()
    }

    pub fn begin(&mut self) {
        self.ops.clear();
        self.clips.clear();
        self.input.begin();
    }
}
