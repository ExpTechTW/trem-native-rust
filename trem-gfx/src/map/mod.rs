//! The map: camera, tiles, what the app drew over them, and pointer input. Replaces
//! MapLibre GL JS for the styles TREM apps use: ExpTech's vector basemap, its terrain
//! as a hillshade, and the app's overlays ([`Overlay`]) in the app's order.

pub mod camera;
#[cfg(feature = "dem")]
pub mod dem;
mod fetch;
pub mod icons;
mod input;
pub mod mvt;
pub mod scene;
pub mod tessellate;
pub mod tiles;

use web_time::Instant;

use camera::{Bounds, Camera, Padding};
use tiles::{Fetch, TileConfig, TileId, TileManager};

use crate::render::map_pass::{MapFrame, MapPass};
use crate::render::Gpu;

pub use fetch::tile_fetch;
pub use input::MapEvent;

/// Where a map's tiles come from, and where its camera starts.
#[derive(Clone, Copy, Debug)]
pub struct MapConfig {
    /// The vector tiles, `{z}`, `{x}` and `{y}` in place of the tile's.
    pub vector_url: &'static str,
    /// Terrain-RGB tiles, for the hillshade; none, no hillshade. Needs the `dem` feature.
    pub terrain_url: Option<&'static str>,
    /// The camera's first centre, lon and lat, and zoom.
    pub center: (f64, f64),
    pub zoom: f64,
}

impl MapConfig {
    pub fn tiles(&self) -> TileConfig {
        TileConfig {
            vector_url: self.vector_url,
            terrain_url: self.terrain_url,
        }
    }
}

/// What an app draws over the basemap, and the order everything goes in: its layers'
/// data, which it keeps, and their GPU buffers, which live as long as the pass.
pub trait Overlay {
    /// The overlay's GPU buffers: made empty with each pass, dropped with it.
    type Buffers: Default;
    /// The texture its icons sample, made with each pass on the thread that makes it.
    fn sprite(gpu: &Gpu) -> Result<wgpu::Texture, String>;
    /// Something drawn changed: the next frame must be drawn.
    fn dirty(&self) -> bool;
    fn set_dirty(&mut self, dirty: bool);
    /// Everything must reach a fresh GPU again: after [`MapEngine::trim`] or a new pass.
    fn mark_all_dirty(&mut self);
    /// Bring the GPU up to date for a frame about to be drawn: only what changed.
    fn prepare(
        &mut self,
        buffers: &mut Self::Buffers,
        pass: &mut MapPass,
        gpu: &Gpu,
        camera: &Camera,
    );
    /// Record the whole map: the basemap's layers and the overlay's, in the app's order.
    fn encode(
        &self,
        buffers: &Self::Buffers,
        pass: &mut MapPass,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        encoder: &mut wgpu::CommandEncoder,
        frame: &MapFrame<'_>,
    );
}

pub struct MapEngine<S: Overlay> {
    pub camera: Camera,
    pub tiles: TileManager,
    pub scene: S,
    pass: Option<MapPass>,
    buffers: S::Buffers,
    vector_draw: Vec<TileId>,
    dem_draw: Vec<TileId>,
    clock: Instant,
    #[cfg(feature = "testing")]
    clock_override: Option<f64>,
    dragging: Option<(f64, f64)>,
    last_click: Option<(Instant, f64, f64)>,
    moved_since_down: bool,
    trimmed: bool,
}

impl<S: Overlay> MapEngine<S> {
    pub fn new(
        config: &MapConfig,
        scene: S,
        fetch: Fetch,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
        size: (f64, f64),
    ) -> Self {
        Self {
            camera: Camera::new(
                config.center.0,
                config.center.1,
                config.zoom,
                size.0,
                size.1,
            ),
            tiles: TileManager::new(fetch, wake, config.tiles()),
            scene,
            pass: None,
            buffers: S::Buffers::default(),
            vector_draw: Vec::new(),
            dem_draw: Vec::new(),
            clock: Instant::now(),
            #[cfg(feature = "testing")]
            clock_override: None,
            dragging: None,
            last_click: None,
            moved_since_down: false,
            trimmed: false,
        }
    }

    /// A test's clock for flights, in ms.
    #[cfg(feature = "testing")]
    pub fn set_clock(&mut self, now_ms: f64) {
        self.clock_override = Some(now_ms);
        self.camera.tick(now_ms);
    }

    fn now_ms(&self) -> f64 {
        #[cfg(feature = "testing")]
        if let Some(ms) = self.clock_override {
            return ms;
        }
        self.clock.elapsed().as_secs_f64() * 1000.0
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        if (self.camera.width - width).abs() > f64::EPSILON
            || (self.camera.height - height).abs() > f64::EPSILON
        {
            self.camera.resize(width, height);
            self.scene.set_dirty(true);
        }
    }

    /// Whether the camera is on its way somewhere or a drag holds it: MapLibre's `isMoving`.
    pub fn is_moving(&self) -> bool {
        self.camera.is_moving() || self.dragging.is_some()
    }

    /// `cameraForBounds` + `fitBounds`, skipping a fit to where the camera already is:
    /// MapLibre animates even a move of zero length, which kept the map redrawing (see
    /// focus.ts). The tolerances are far below a pixel.
    pub fn fit_bounds(
        &mut self,
        bounds: Bounds,
        padding: Padding,
        max_zoom: f64,
        duration_ms: f64,
    ) {
        let Some(target) = self.camera.for_bounds(bounds, padding, max_zoom) else {
            return;
        };
        if !self.is_moving() {
            let (lon, lat) = self.camera.center();
            if (self.camera.zoom - target.zoom).abs() < 1e-6
                && (lon - target.lon).abs() < 1e-9
                && (lat - target.lat).abs() < 1e-9
            {
                return;
            }
        }
        let now = self.now_ms();
        self.camera.fly(target, duration_ms, now);
        self.scene.set_dirty(true);
    }

    pub fn needs_frame(&self) -> bool {
        self.scene.dirty() || self.camera.is_moving()
    }

    pub fn wants_animation(&self) -> bool {
        self.camera.is_moving()
    }

    /// Give back every GPU resource while nothing can be seen.
    pub fn trim(&mut self) {
        if self.trimmed {
            return;
        }
        self.trimmed = true;
        self.tiles.trim();
        self.pass = None;
        self.buffers = S::Buffers::default();
        self.vector_draw.clear();
        self.dem_draw.clear();
        self.scene.mark_all_dirty();
        log::info!(target: "map", "視窗收起：釋放地圖的 GPU 資源");
    }

    /// Whether `prepare` would first have to make the pipelines for `format`.
    pub fn needs_pass(&self, format: wgpu::TextureFormat) -> bool {
        self.pass.as_ref().is_none_or(|p| p.format() != format)
    }

    /// The pipelines and the sprite for `format`, as `prepare` makes them: on any
    /// thread, ahead of the first frame.
    pub fn new_pass(gpu: &Gpu, format: wgpu::TextureFormat) -> Result<MapPass, String> {
        let sprite = S::sprite(gpu)?;
        MapPass::new(gpu, format, &sprite)
    }

    /// Pipelines made elsewhere, ahead of the first frame, as `prepare` would have made them.
    pub fn install_pass(&mut self, pass: MapPass) {
        self.pass = Some(pass);
        self.buffers = S::Buffers::default();
        self.scene.mark_all_dirty();
    }

    /// Bring tiles and geometry up to date for a frame about to be drawn.
    pub fn prepare(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> Result<(), String> {
        self.trimmed = false;
        if self.needs_pass(format) {
            self.install_pass(Self::new_pass(gpu, format)?);
        }
        let now = self.now_ms();
        self.camera.tick(now);
        if let Some(pass) = &self.pass {
            self.tiles.poll(gpu, &pass.shade_layout, now);
        }
        let (vector, dem) = self.tiles.update(&self.camera, now);
        self.vector_draw = vector;
        self.dem_draw = dem;
        if let Some(pass) = &mut self.pass {
            self.scene
                .prepare(&mut self.buffers, pass, gpu, &self.camera);
        }
        self.scene.set_dirty(false);
        Ok(())
    }

    pub fn encode(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        encoder: &mut wgpu::CommandEncoder,
        dpr: f64,
    ) {
        if let Some(pass) = &mut self.pass {
            self.scene.encode(
                &self.buffers,
                pass,
                gpu,
                view,
                encoder,
                &MapFrame {
                    camera: &self.camera,
                    tiles: &self.tiles,
                    vector_draw: &self.vector_draw,
                    dem_draw: &self.dem_draw,
                    dpr,
                },
            );
        }
    }

    /// A tile arrived: draw again. Called when the worker's wake reaches the main loop.
    pub fn tile_arrived(&mut self) {
        self.scene.set_dirty(true);
    }

    /// All wanted tiles have answered, for the screenshot mode.
    pub fn settled(&self) -> bool {
        self.tiles.settled(&self.camera)
    }
}
