//! Post-raster crop masks. The geographic region stays a rectangle; this only
//! shapes the finished image. Hexagon crop writes RGBA with transparent corners.

use serde::Deserialize;
use crate::geo::Bounds;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Crop {
    #[default]
    Square,
    Hexagon,
}

/// Intersect a segment's remaining parameter range with -limit <= value <= limit.
fn clip_axis(start: f64, end: f64, limit: f64, enter: &mut f64, exit: &mut f64) -> bool {
    if start == end {
        return start.abs() <= limit;
    }
    let t0 = (-limit - start) / (end - start);
    let t1 = (limit - start) / (end - start);
    *enter = enter.max(t0.min(t1));
    *exit = exit.min(t0.max(t1));
    *enter < *exit
}

/// Clip each original GPS segment in the same linear lat/lon projection as the
/// image, then measure the visible part on the sphere. Never join separate runs.
pub fn visible_miles(tracks: &[&[[f64; 2]]], bounds: Bounds, crop: Crop) -> f64 {
    const EARTH_RADIUS_MI: f64 = 6_371_008.8 / 1609.344;
    let width = bounds.br_lon - bounds.ul_lon;
    let height = bounds.ul_lat - bounds.br_lat;
    if width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let project = |[lat, lon]: [f64; 2]| {
        (2.0 * (lon - bounds.ul_lon) / width - 1.0, 2.0 * (bounds.ul_lat - lat) / height - 1.0)
    };
    let sqrt3 = 3.0_f64.sqrt();
    let mut total = 0.0;
    for track in tracks {
        for segment in track.windows(2) {
            let [lat, lon] = segment[0];
            let [lat2, lon2] = segment[1];
            if lat.abs() > 90.0 || lat2.abs() > 90.0 || lon.abs() > 180.0 || lon2.abs() > 180.0 {
                continue;
            }
            let (x0, y0) = project(segment[0]);
            let (x1, y1) = project(segment[1]);
            let (mut enter, mut exit) = (0.0, 1.0);
            let visible = match crop {
                Crop::Square => {
                    clip_axis(x0, x1, 1.0, &mut enter, &mut exit)
                        && clip_axis(y0, y1, 1.0, &mut enter, &mut exit)
                }
                Crop::Hexagon => {
                    // Three pairs of parallel sides of a pointy-top hexagon.
                    let (u, v) = (x0 / sqrt3, x1 / sqrt3);
                    clip_axis(u, v, 0.5, &mut enter, &mut exit)
                        && clip_axis(y0 + u, y1 + v, 1.0, &mut enter, &mut exit)
                        && clip_axis(y0 - u, y1 - v, 1.0, &mut enter, &mut exit)
                }
            };
            if !visible {
                continue;
            }
            let a = (lat + enter * (lat2 - lat)).to_radians();
            let b = (lat + exit * (lat2 - lat)).to_radians();
            let dlon = ((exit - enter) * (lon2 - lon)).to_radians();
            let hav = ((b - a) / 2.0).sin().powi(2)
                + a.cos() * b.cos() * (dlon / 2.0).sin().powi(2);
            total += 2.0 * EARTH_RADIUS_MI * hav.sqrt().min(1.0).asin();
        }
    }
    total
}

/// Pointy-top regular hexagon: center-to-vertex radius `r`, pixel coords.
fn in_pointy_hex(dx: f64, dy: f64, r: f64) -> bool {
    let x = dx.abs();
    let y = dy.abs();
    let sqrt3 = 3.0_f64.sqrt();
    x <= r * sqrt3 * 0.5 && y <= r - x / sqrt3
}

/// Coverage of a pixel in a pointy-top hexagon (2×2 samples).
fn hex_coverage(x: usize, y: usize, cx: f64, cy: f64, r: f64) -> f64 {
    let offs = [0.25, 0.75];
    let mut inside = 0u8;
    for &oy in &offs {
        for &ox in &offs {
            if in_pointy_hex(x as f64 + ox - cx, y as f64 + oy - cy, r) {
                inside += 1;
            }
        }
    }
    inside as f64 / 4.0
}

/// RGB square → RGBA with a pointy-top hexagon; outside is transparent.
pub fn mask_hexagon_rgba(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let cx = width as f64 * 0.5;
    let cy = height as f64 * 0.5;
    let r = width.min(height) as f64 * 0.5 - 0.5;
    let mut out = vec![0u8; w * h * 4];
    if r <= 1.0 {
        for i in 0..w * h {
            let s = i * 3;
            let d = i * 4;
            out[d] = rgb[s];
            out[d + 1] = rgb[s + 1];
            out[d + 2] = rgb[s + 2];
            out[d + 3] = 255;
        }
        return out;
    }
    for y in 0..h {
        for x in 0..w {
            let s = (y * w + x) * 3;
            let d = (y * w + x) * 4;
            let a = (hex_coverage(x, y, cx, cy, r) * 255.0).round() as u8;
            out[d] = rgb[s];
            out[d + 1] = rgb[s + 1];
            out[d + 2] = rgb[s + 2];
            out[d + 3] = a;
        }
    }
    out
}

/// Apply the crop. Hexagon returns RGBA (`alpha = true`); square keeps RGB.
pub fn apply_crop(rgb: Vec<u8>, width: u32, height: u32, crop: Crop) -> (Vec<u8>, bool) {
    match crop {
        Crop::Square => (rgb, false),
        Crop::Hexagon => (mask_hexagon_rgba(&rgb, width, height), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mileage_clips_crossings_and_counts_repeated_runs_separately() {
        let bounds = Bounds::from_corners(1.0, -1.0, -1.0, 1.0);
        let crossing = [[0.0, -2.0], [0.0, 2.0]];
        let partial = [[0.0, 0.0], [0.0, -2.0]];
        let outside = [[2.0, -1.0], [2.0, 1.0]];
        let tracks = [&crossing[..], &crossing[..], &partial[..], &outside[..]];
        let square = visible_miles(&tracks, bounds, Crop::Square);
        assert!((square - 5.0 * 69.0934).abs() < 0.001);
        let hex = visible_miles(&tracks, bounds, Crop::Hexagon);
        assert!((hex - square * 3.0_f64.sqrt() / 2.0).abs() < 1e-6);
    }

    #[test]
    fn hex_mileage_excludes_corners_and_clips_sloped_edges() {
        let bounds = Bounds::from_corners(1.0, -1.0, -1.0, 1.0);
        let track = [[-1.0, 0.5], [1.0, 0.5]];
        let corner = [[0.9, 0.5], [0.9, 0.8]];
        let miles = visible_miles(&[&track, &corner], bounds, Crop::Hexagon);
        let expected = 2.0 * (1.0 - 0.5 / 3.0_f64.sqrt()) * 69.0934;
        assert!((miles - expected).abs() < 0.001);
    }

    #[test]
    fn center_inside_corners_out() {
        let r = 100.0;
        assert!(in_pointy_hex(0.0, 0.0, r));
        assert!(in_pointy_hex(0.0, r - 1.0, r));
        assert!(!in_pointy_hex(r, 0.0, r));
        assert!(!in_pointy_hex(r - 1.0, r - 1.0, r));
    }

    #[test]
    fn hex_mask_clears_corners() {
        let w = 32u32;
        let h = 32u32;
        let rgb = vec![255u8; (w * h * 3) as usize];
        let rgba = mask_hexagon_rgba(&rgb, w, h);
        assert_eq!(rgba[3], 0);
        let c = ((15 * 32 + 15) * 4) as usize;
        assert_eq!(&rgba[c..c + 4], &[255, 255, 255, 255]);
    }
}
