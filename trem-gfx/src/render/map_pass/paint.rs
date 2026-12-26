//! MapLibre's paint values as the shaders take them.

/// Premultiplied, gamma-space colour from `#rrggbb`.
pub const fn rgb(r: u8, g: u8, b: u8) -> [f32; 4] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

pub fn with_alpha(c: [u8; 4], a: f32) -> [f32; 4] {
    let alpha = a * f32::from(c[3]) / 255.0;
    [
        f32::from(c[0]) / 255.0 * alpha,
        f32::from(c[1]) / 255.0 * alpha,
        f32::from(c[2]) / 255.0 * alpha,
        alpha,
    ]
}

/// MapLibre's linear `interpolate` over zoom, clamped at its ends.
pub fn lerp_zoom(zoom: f64, z0: f64, v0: f64, z1: f64, v1: f64) -> f32 {
    let t = ((zoom - z0) / (z1 - z0)).clamp(0.0, 1.0);
    (v0 + (v1 - v0) * t) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_functions_clamp_at_their_ends() {
        assert_eq!(lerp_zoom(4.0, 5.0, 0.2, 10.0, 0.6), 0.2);
        assert_eq!(lerp_zoom(12.0, 5.0, 0.2, 10.0, 0.6), 0.6);
        assert!((lerp_zoom(7.5, 5.0, 0.2, 10.0, 0.6) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn colours_come_out_premultiplied() {
        let c = with_alpha([255, 0, 0, 255], 0.25);
        assert!((c[0] - 0.25).abs() < 1e-6 && (c[3] - 0.25).abs() < 1e-6);
    }
}
