//! Tile numbers: which ones a camera sees, at which zoom.

use crate::map::camera::{lat_of, Camera};

const BASEMAP_MAX_ZOOM: u8 = 9;
const TERRAIN_MAX_ZOOM: u8 = 11;
/// Deliberately wider than Taiwan so the edge of the DEM never appears as a hard
/// line while the user pans around.
const TERRAIN_BOUNDS: [f64; 4] = [110.0, 10.0, 132.0, 35.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    pub fn parent(self) -> Option<Self> {
        (self.z > 0).then(|| Self {
            z: self.z - 1,
            x: self.x / 2,
            y: self.y / 2,
        })
    }

    pub fn children(self) -> [Self; 4] {
        let (z, x, y) = (self.z + 1, self.x * 2, self.y * 2);
        [
            Self { z, x, y },
            Self { z, x: x + 1, y },
            Self { z, x, y: y + 1 },
            Self {
                z,
                x: x + 1,
                y: y + 1,
            },
        ]
    }

    /// `template` with this tile's `{z}`, `{x}` and `{y}`.
    pub(super) fn url(self, template: &str) -> String {
        template
            .replace("{z}", &self.z.to_string())
            .replace("{x}", &self.x.to_string())
            .replace("{y}", &self.y.to_string())
    }
}

/// The tiles at `z` the camera can see.
pub fn covering(camera: &Camera, z: u8) -> Vec<TileId> {
    let n = 1u32 << z;
    let (left, top) = camera.screen_to_merc(0.0, 0.0);
    let (right, bottom) = camera.screen_to_merc(camera.width, camera.height);
    let span = f64::from(n);
    let x0 = (left * span).floor() as i64;
    let x1 = (right * span).floor() as i64;
    let y0 = ((top * span).floor() as i64).max(0);
    let y1 = ((bottom * span).floor() as i64).min(i64::from(n) - 1);
    let mut out = Vec::new();
    for y in y0..=y1 {
        for x in x0..=x1 {
            out.push(TileId {
                z,
                x: x.rem_euclid(i64::from(n)) as u32,
                y: y as u32,
            });
        }
    }
    out
}

pub fn vector_zoom(zoom: f64) -> u8 {
    (zoom.floor().max(0.0) as u8).min(BASEMAP_MAX_ZOOM)
}

pub fn dem_zoom(zoom: f64) -> u8 {
    (zoom.round().max(0.0) as u8).min(TERRAIN_MAX_ZOOM)
}

/// The terrain tiles the camera needs: those of its view within the DEM's bounds.
pub(super) fn covering_dem(camera: &Camera) -> Vec<TileId> {
    let mut ids = covering(camera, dem_zoom(camera.zoom));
    ids.retain(|id| dem_in_bounds(*id));
    ids
}

fn dem_in_bounds(id: TileId) -> bool {
    let n = f64::from(1u32 << id.z);
    let west = f64::from(id.x) / n * 360.0 - 180.0;
    let east = f64::from(id.x + 1) / n * 360.0 - 180.0;
    let north = lat_of(f64::from(id.y) / n);
    let south = lat_of(f64::from(id.y + 1) / n);
    east > TERRAIN_BOUNDS[0]
        && west < TERRAIN_BOUNDS[2]
        && north > TERRAIN_BOUNDS[1]
        && south < TERRAIN_BOUNDS[3]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_levels_follow_maplibre() {
        assert_eq!(vector_zoom(6.8), 6);
        assert_eq!(vector_zoom(11.5), 9);
        assert_eq!(dem_zoom(6.8), 7);
        assert_eq!(dem_zoom(12.0), 11);
    }

    #[test]
    fn the_tiles_of_the_initial_view_cover_taiwan() {
        let cam = Camera::new(121.6, 23.5, 6.8, 1280.0, 815.0);
        let tiles = covering(&cam, 6);
        // lon 121.6 at z6 is column 53, lat 23.5 row 27.
        assert!(tiles.contains(&TileId { z: 6, x: 53, y: 27 }));
        assert!(tiles.iter().all(|t| t.z == 6));
    }

    #[test]
    fn dem_stops_outside_its_bounds() {
        assert!(dem_in_bounds(TileId {
            z: 7,
            x: 107,
            y: 55
        }));
        assert!(!dem_in_bounds(TileId { z: 7, x: 10, y: 55 }));
    }
}
