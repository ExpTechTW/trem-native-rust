//! One frame's camera and tiles, and the uniforms that put a draw in its place.

use bytemuck::{Pod, Zeroable};

use crate::map::camera::Camera;
use crate::map::scene::ORIGIN;
use crate::map::tiles::{TileId, TileManager};

/// The world's width at zoom 0, in pixels, as MapLibre has it.
pub(super) const WORLD: f64 = 512.0;

/// One draw's uniforms.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Draw {
    pub origin: [f32; 2],
    pub scale: f32,
    pub extent: f32,
    pub color: [f32; 4],
    pub width: f32,
    pub opacity: f32,
    pub use_lookup: f32,
    pub icon_size: f32,
}

/// What one frame draws.
#[derive(Clone, Copy)]
pub struct MapFrame<'a> {
    pub camera: &'a Camera,
    pub tiles: &'a TileManager,
    pub vector_draw: &'a [TileId],
    pub dem_draw: &'a [TileId],
    pub dpr: f64,
}

impl MapFrame<'_> {
    /// The world's width on screen, in physical pixels.
    fn world_px(&self) -> f64 {
        WORLD * 2f64.powf(self.camera.zoom) * self.dpr
    }

    /// Where a tile's corner is, in physical pixels, and how large one of its `extent`
    /// units is.
    pub fn tile_place(&self, id: TileId, extent: u32) -> ([f32; 2], f32) {
        let n = f64::from(1u32 << id.z);
        let (sx, sy) = self
            .camera
            .to_screen(f64::from(id.x) / n, f64::from(id.y) / n);
        (
            [(sx * self.dpr) as f32, (sy * self.dpr) as f32],
            (self.world_px() / n / f64::from(extent)) as f32,
        )
    }

    /// A draw of overlay geometry, which is stored relative to [`ORIGIN`].
    pub fn overlay(&self, color: [f32; 4], width: f32, opacity: f32, icon_size: f32) -> Draw {
        let (sx, sy) = self.camera.to_screen(ORIGIN.0, ORIGIN.1);
        Draw {
            origin: [(sx * self.dpr) as f32, (sy * self.dpr) as f32],
            scale: self.world_px() as f32,
            extent: 0.0,
            color,
            width,
            opacity,
            use_lookup: 0.0,
            icon_size,
        }
    }
}

/// The uniform slots of one vector tile's draws, a slot for each part of its mesh.
pub struct TileSlots {
    pub id: TileId,
    pub global: Option<u32>,
    pub city: Option<u32>,
    pub town: Option<u32>,
    pub town_line: Option<u32>,
    pub city_line: Option<u32>,
}
