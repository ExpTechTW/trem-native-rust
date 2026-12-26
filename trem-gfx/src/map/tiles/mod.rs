//! Which tiles the camera needs, fetching and cutting them off the main thread,
//! and holding them on the GPU within a budget.
//!
//! Tile choice follows MapLibre: vector z = floor(zoom), DEM z = round(zoom), both
//! 512 px and overscaled past their maxzoom. While a tile loads, a loaded parent or
//! its children stand in, so a pan or zoom leaves no hole.

mod cover;
mod store;
mod upload;

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::camera::Camera;
#[cfg(feature = "dem")]
use super::dem;
use super::tessellate::{self, TileMesh};
use crate::render::Gpu;
use cover::covering_dem;
use store::Store;

pub use cover::{covering, dem_zoom, vector_zoom, TileId};
pub use upload::{DemGpu, VectorGpu};

const VECTOR_BUDGET: u64 = 64 * 1024 * 1024;
const DEM_BUDGET: u64 = 48 * 1024 * 1024;

/// Where the tiles come from: `{z}`, `{x}` and `{y}` stand for the tile's.
#[derive(Clone, Copy, Debug)]
pub struct TileConfig {
    /// ExpTech's vector basemap (MVT: `global`, `city`, `town`).
    pub vector_url: &'static str,
    /// Mapbox Terrain-RGB, for the hillshade; none, no hillshade. Needs the `dem` feature.
    pub terrain_url: Option<&'static str>,
}

type Body = Result<Option<Arc<Vec<u8>>>, String>;
/// Called with a URL; answers with the body, None for an empty tile, Err on failure.
pub type Reply = Box<dyn FnOnce(Body) + Send>;
pub type Fetch = Arc<dyn Fn(String, Reply) + Send + Sync>;

enum Loaded {
    Vector(TileId, Result<Option<TileMesh>, String>),
    #[cfg(feature = "dem")]
    Dem(TileId, Result<Option<dem::Baked>, String>),
}

pub struct TileManager {
    fetch: Fetch,
    wake: Arc<dyn Fn() + Send + Sync>,
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    vector: Store<VectorGpu>,
    dem: Store<DemGpu>,
    /// Counts the frames, so that a tile's last use can be told.
    tick: u64,
    vector_url: &'static str,
    terrain_url: Option<&'static str>,
    /// Upload the line vertices' town codes as well.
    line_codes: bool,
}

impl TileManager {
    pub fn new(fetch: Fetch, wake: Arc<dyn Fn() + Send + Sync>, config: TileConfig) -> Self {
        let (tx, rx) = channel();
        if cfg!(not(feature = "dem")) && config.terrain_url.is_some() {
            log::warn!(target: "map", "沒有 dem 功能：不載入地形圖磚");
        }
        Self {
            fetch,
            wake,
            tx,
            rx,
            vector: Store::new(VECTOR_BUDGET),
            dem: Store::new(DEM_BUDGET),
            tick: 0,
            vector_url: config.vector_url,
            terrain_url: config.terrain_url.filter(|_| cfg!(feature = "dem")),
            line_codes: false,
        }
    }

    /// Keep each line vertex's town code on the GPU ([`VectorGpu::line_code_vb`]), for
    /// [`crate::render::map_pass::MapPass::draw_tile_lines_coded`]. Off by default; set
    /// it before tiles load, since a tile already up is not uploaded again.
    pub fn keep_line_codes(&mut self, on: bool) {
        self.line_codes = on;
    }

    pub fn gpu_bytes(&self) -> (u64, u64) {
        (self.vector.bytes(), self.dem.bytes())
    }

    /// Fetch `url` and make of the answer what `poll` takes, both off the main thread.
    fn request(&self, url: String, load: impl FnOnce(Body) -> Loaded + Send + 'static) {
        let tx = self.tx.clone();
        let wake = self.wake.clone();
        (self.fetch)(
            url,
            Box::new(move |body| {
                let _ = tx.send(load(body));
                wake();
            }),
        );
    }

    fn request_vector(&mut self, id: TileId) {
        self.vector.loading(id);
        self.request(id.url(self.vector_url), move |body| {
            let mesh = body.map(|body| body.and_then(|b| tessellate::tessellate(&b)));
            Loaded::Vector(id, mesh)
        });
    }

    #[cfg(not(feature = "dem"))]
    fn request_dem(&mut self, _id: TileId, _url: &str) {}

    #[cfg(feature = "dem")]
    fn request_dem(&mut self, id: TileId, url: &str) {
        self.dem.loading(id);
        self.request(id.url(url), move |body| {
            let baked = body.map(|body| {
                body.and_then(|b| {
                    let image = image::load_from_memory_with_format(&b, image::ImageFormat::Png)
                        .ok()?
                        .into_rgb8();
                    dem::bake(image.as_raw(), image.width(), u32::from(id.z), id.y)
                })
            });
            Loaded::Dem(id, baked)
        });
    }

    /// Take what the workers finished onto the GPU. True when anything arrived.
    #[cfg_attr(not(feature = "dem"), allow(unused_variables))]
    pub fn poll(&mut self, gpu: &Gpu, shade_layout: &wgpu::BindGroupLayout, now_ms: f64) -> bool {
        let mut any = false;
        while let Ok(loaded) = self.rx.try_recv() {
            any = true;
            match loaded {
                Loaded::Vector(id, Ok(Some(mesh))) => {
                    let tile = upload::upload_vector(gpu, &mesh, self.line_codes);
                    let bytes = tile.bytes;
                    self.vector.ready(id, tile, bytes, self.tick);
                }
                Loaded::Vector(id, Ok(None)) => self.vector.empty(id),
                Loaded::Vector(id, Err(e)) => {
                    log::debug!(target: "map", "圖磚 {}/{}/{} 取得失敗：{e}", id.z, id.x, id.y);
                    self.vector.failed(id, now_ms);
                }
                #[cfg(feature = "dem")]
                Loaded::Dem(id, Ok(Some(baked))) => {
                    let tile = upload::upload_dem(gpu, shade_layout, &baked);
                    let bytes = tile.bytes;
                    self.dem.ready(id, tile, bytes, self.tick);
                }
                #[cfg(feature = "dem")]
                Loaded::Dem(id, Ok(None)) => self.dem.empty(id),
                #[cfg(feature = "dem")]
                Loaded::Dem(id, Err(e)) => {
                    log::debug!(target: "map", "地形圖磚 {}/{}/{} 取得失敗：{e}", id.z, id.x, id.y);
                    self.dem.failed(id, now_ms);
                }
            }
        }
        any
    }

    /// Ask for what the camera needs and evict past the budget. Returns what to
    /// draw this frame, parents first so a child overdraws them.
    pub fn update(&mut self, camera: &Camera, now_ms: f64) -> (Vec<TileId>, Vec<TileId>) {
        self.tick += 1;

        let wanted = covering(camera, vector_zoom(camera.zoom));
        for &id in &wanted {
            if self.vector.missing(id, now_ms) {
                self.request_vector(id);
            }
        }
        let vector_draw = self.vector.choose(&wanted, self.tick);
        self.vector.evict(self.tick);

        let mut dem_draw = Vec::new();
        if let Some(url) = self.terrain_url {
            let wanted = covering_dem(camera);
            for &id in &wanted {
                if self.dem.missing(id, now_ms) {
                    self.request_dem(id, url);
                }
            }
            dem_draw = self.dem.choose(&wanted, self.tick);
            self.dem.evict(self.tick);
        }
        (vector_draw, dem_draw)
    }

    /// Every wanted tile has answered (loaded, or known to be empty).
    pub fn settled(&self, camera: &Camera) -> bool {
        covering(camera, vector_zoom(camera.zoom))
            .into_iter()
            .all(|id| self.vector.answered(id))
            && (self.terrain_url.is_none()
                || covering_dem(camera)
                    .into_iter()
                    .all(|id| self.dem.answered(id)))
    }

    pub fn vector_tile(&self, id: TileId) -> Option<&VectorGpu> {
        self.vector.get(id)
    }

    pub fn dem_tile(&self, id: TileId) -> Option<&DemGpu> {
        self.dem.get(id)
    }

    /// Give every GPU resource back. The tiles are in the HTTP cache: a re-show is
    /// quick, and a hidden window should hold nothing.
    pub fn trim(&mut self) {
        self.vector.clear();
        self.dem.clear();
        // What has arrived is dropped; an answer still in flight is taken when it comes.
        while self.rx.try_recv().is_ok() {}
    }
}
