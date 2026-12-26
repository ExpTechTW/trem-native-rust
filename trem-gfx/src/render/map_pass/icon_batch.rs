//! An app's symbols as icon instances.

use bytemuck::{Pod, Zeroable};

use super::dyn_buffer::{DynBuffer, Range};
use super::frame::WORLD;
use crate::map::camera::{merc_x, merc_y};
use crate::map::icons::{SpriteIcon, SpriteLayout};
use crate::map::scene::{self, Symbol};
use crate::render::Gpu;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct IconInstance {
    pos: [f32; 2],
    size_opacity: [f32; 2],
    rect: [f32; 4],
}

/// The symbols by their sort key, lowest first.
fn in_order<I>(symbols: &[Symbol<I>]) -> impl Iterator<Item = &Symbol<I>> {
    let mut order: Vec<&Symbol<I>> = symbols.iter().collect();
    order.sort_by(|a, b| a.sort.total_cmp(&b.sort));
    order.into_iter()
}

/// Icon instances for one upload: each layer's symbols, as a range of one buffer.
pub struct IconBatch {
    layout: SpriteLayout,
    instances: Vec<IconInstance>,
}

impl IconBatch {
    /// For icons in a sprite laid out as `layout`.
    pub fn new(layout: SpriteLayout) -> Self {
        Self {
            layout,
            instances: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.instances.clear();
    }

    fn push_range<'s, I: SpriteIcon + 's>(
        &mut self,
        symbols: impl Iterator<Item = &'s Symbol<I>>,
    ) -> Range {
        let start = self.instances.len() as u32;
        let layout = self.layout;
        self.instances.extend(symbols.map(|s| IconInstance {
            pos: scene::rel(s.lon, s.lat),
            size_opacity: [s.icon.natural(), s.opacity],
            rect: layout.uv_rect(s.icon.cell()),
        }));
        Range {
            start,
            count: self.instances.len() as u32 - start,
        }
    }

    /// Every symbol, in sort order: `icon-allow-overlap`.
    pub fn push<I: SpriteIcon>(&mut self, symbols: &[Symbol<I>]) -> Range {
        self.push_range(in_order(symbols))
    }

    /// `icon-allow-overlap` off: place in sort order, leaving out what would collide.
    pub fn push_placed<I: SpriteIcon>(
        &mut self,
        symbols: &[Symbol<I>],
        zoom: f64,
        icon_size: f32,
    ) -> Range {
        let world = WORLD * 2f64.powf(zoom);
        let mut placed: Vec<(f64, f64, f64)> = Vec::new();
        self.push_range(in_order(symbols).filter(|s| {
            let x = merc_x(s.lon) * world;
            let y = merc_y(s.lat) * world;
            // MapLibre's collision box: the icon plus its 2 px of icon-padding.
            let half = f64::from(s.icon.natural() * icon_size) / 2.0 + 2.0;
            let hit = placed
                .iter()
                .any(|(px, py, ph)| (x - px).abs() < half + ph && (y - py).abs() < half + ph);
            if !hit {
                placed.push((x, y, half));
            }
            !hit
        }))
    }

    /// Write them all to `buffer`.
    pub fn upload(&self, gpu: &Gpu, buffer: &mut DynBuffer) {
        buffer.write(gpu, bytemuck::cast_slice(&self.instances));
    }
}
