//! The map under a pointer, a wheel and the keys, as MapLibre takes them.

use web_time::Instant;

use super::{camera, MapEngine, Overlay};

/// A second click this soon, this near, is a double click.
const DOUBLE_CLICK_MS: u128 = 400;
const DOUBLE_CLICK_PX: f64 = 8.0;
const DOUBLE_CLICK_ZOOM_MS: f64 = 300.0;

/// What reaches focus.ts: MapLibre's mousedown, mouseup, wheel, touchstart, and a
/// `movestart` that carries an originating event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapEvent {
    MouseDown,
    MouseUp,
    Wheel,
    TouchStart,
    UserMove,
}

impl<S: Overlay> MapEngine<S> {
    pub fn pointer_down(&mut self, x: f64, y: f64) -> Vec<MapEvent> {
        self.dragging = Some((x, y));
        self.moved_since_down = false;
        self.camera.stop();
        vec![MapEvent::MouseDown]
    }

    /// The first move of a drag starts a user's move; the rest only pan.
    pub fn pointer_move(&mut self, x: f64, y: f64) -> Option<MapEvent> {
        let (px, py) = self.dragging?;
        if (x - px).abs() < f64::EPSILON && (y - py).abs() < f64::EPSILON {
            return None;
        }
        self.camera.pan_by(x - px, y - py);
        self.dragging = Some((x, y));
        self.scene.set_dirty(true);
        let first = !self.moved_since_down;
        self.moved_since_down = true;
        first.then_some(MapEvent::UserMove)
    }

    pub fn pointer_up(&mut self, x: f64, y: f64) -> Vec<MapEvent> {
        if self.dragging.take().is_none() {
            return Vec::new();
        }
        if !self.moved_since_down {
            let now = Instant::now();
            let double = self.last_click.is_some_and(|(at, px, py)| {
                now.duration_since(at).as_millis() < DOUBLE_CLICK_MS
                    && (x - px).abs() < DOUBLE_CLICK_PX
                    && (y - py).abs() < DOUBLE_CLICK_PX
            });
            if double {
                self.last_click = None;
                self.zoom_animated(1.0, x, y);
            } else {
                self.last_click = Some((now, x, y));
            }
        }
        vec![MapEvent::MouseUp]
    }

    fn zoom_animated(&mut self, delta: f64, x: f64, y: f64) {
        let mut probe = self.camera.clone();
        probe.zoom_at(delta, x, y);
        let (lon, lat) = probe.center();
        let now = self.now_ms();
        self.camera.fly(
            camera::Target {
                lon,
                lat,
                zoom: probe.zoom,
            },
            DOUBLE_CLICK_ZOOM_MS,
            now,
        );
        self.scene.set_dirty(true);
    }

    /// MapLibre's scroll zoom: a smooth scale from the wheel delta. `pixels` is true
    /// for a trackpad, whose deltas are small and frequent.
    pub fn wheel(&mut self, delta: f64, pixels: bool, x: f64, y: f64) -> Vec<MapEvent> {
        const TRACKPAD_RATE: f64 = 1.0 / 100.0;
        const WHEEL_RATE: f64 = 1.0 / 450.0;
        let rate = if pixels { TRACKPAD_RATE } else { WHEEL_RATE };
        let mut scale = 2.0 / (1.0 + (-(delta * rate).abs()).exp());
        if delta > 0.0 && scale != 0.0 {
            scale = 1.0 / scale;
        }
        self.camera.zoom_at(scale.log2(), x, y);
        self.scene.set_dirty(true);
        vec![MapEvent::Wheel, MapEvent::UserMove]
    }

    /// A key's pan or zoom, about the middle of the map.
    pub fn key_move(&mut self, dx: f64, dy: f64, dz: f64) {
        if dz != 0.0 {
            self.camera
                .zoom_at(dz, self.camera.width / 2.0, self.camera.height / 2.0);
        } else {
            self.camera.pan_by(dx, dy);
        }
        self.scene.set_dirty(true);
    }

    pub fn pinch(&mut self, delta: f64, x: f64, y: f64) -> Vec<MapEvent> {
        self.camera.zoom_at((1.0 + delta).max(0.1).log2(), x, y);
        self.scene.set_dirty(true);
        vec![MapEvent::TouchStart, MapEvent::UserMove]
    }
}
