//! Polyline rasterization for common-path maps.

use crate::geo::Bounds;
use crate::gradient::Gradient;

pub fn bresenham(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<(i32, i32)> {
    let mut pts = Vec::new();
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    let mut x = x0;
    let mut y = y0;
    loop {
        pts.push((x, y));
        if x == x1 && y == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    pts
}

fn path_counts_to_t(count: f64, vmax: f64) -> f64 {
    if vmax <= 1.0 {
        0.0
    } else {
        ((count - 1.0) / (vmax - 1.0)).clamp(0.0, 1.0)
    }
}

struct Segment {
    a: [f64; 2],
    b: [f64; 2],
    weight: f64,
}

fn segments_from_paths(
    polylines: &[Vec<[f64; 2]>],
    node_weights: &[Vec<f64>],
    path_counts: &[u32],
) -> Vec<Segment> {
    let mut segs = Vec::new();
    for (i, poly) in polylines.iter().enumerate() {
        if poly.len() < 2 {
            continue;
        }
        let w = node_weights.get(i);
        let count = path_counts.get(i).copied().unwrap_or(1) as f64;
        for j in 0..poly.len() - 1 {
            let weight = if let Some(ws) = w {
                if ws.len() == poly.len() {
                    0.5 * (ws[j] + ws[j + 1])
                } else {
                    count
                }
            } else {
                count
            };
            segs.push(Segment {
                a: poly[j],
                b: poly[j + 1],
                weight,
            });
        }
    }
    segs
}

// A transparent path layer uses straight RGBA so faint edges can be
// composited over any map. Solid renders keep the original RGB layout.
struct Surface {
    pixels: Vec<u8>,
    channels: usize,
}

impl Surface {
    fn pixel(&mut self, index: usize) -> &mut [u8] {
        let start = index * self.channels;
        &mut self.pixels[start..start + self.channels]
    }
}

fn paint_brush(img: &mut Surface, width: u32, height: u32, x: i32, y: i32, color: [u8; 3], radius: f64) {
    let w = width as i32;
    let h = height as i32;
    let r = radius.max(0.5);
    let ri = r.ceil() as i32;
    let r2 = r * r;
    for dy in -ri..=ri {
        for dx in -ri..=ri {
            let dfx = dx as f64;
            let dfy = dy as f64;
            if dfx * dfx + dfy * dfy > r2 {
                continue;
            }
            let px = x + dx;
            let py = y + dy;
            if px >= 0 && py >= 0 && px < w && py < h {
                let pixel = img.pixel((py as u32 * width + px as u32) as usize);
                pixel[..3].copy_from_slice(&color);
                if let Some(alpha) = pixel.get_mut(3) {
                    *alpha = 255;
                }
            }
        }
    }
}

fn dist_to_segment_sq(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let abx = bx - ax;
    let aby = by - ay;
    let apx = px - ax;
    let apy = py - ay;
    let ab2 = abx * abx + aby * aby;
    let t = if ab2 < 1e-12 {
        0.0
    } else {
        ((apx * abx + apy * aby) / ab2).clamp(0.0, 1.0)
    };
    let dx = px - (ax + t * abx);
    let dy = py - (ay + t * aby);
    dx * dx + dy * dy
}

/// Coverage for a circular stroke of radius `r` with ~1px antialias falloff.
fn stroke_coverage(dist: f64, radius: f64) -> f64 {
    let aa = 0.75;
    let outer = radius + aa;
    if dist >= outer {
        return 0.0;
    }
    let inner = (radius - aa).max(0.0);
    if dist <= inner {
        return 1.0;
    }
    (outer - dist) / (outer - inner)
}

fn blend_pixel(img: &mut Surface, width: u32, height: u32, x: i32, y: i32, color: [u8; 3], alpha: f64) {
    if alpha <= 0.0 {
        return;
    }
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let pixel = img.pixel((y as u32 * width + x as u32) as usize);
    let previous = pixel.get(3).copied().unwrap_or(255) as f64 / 255.0;
    let coverage = alpha + previous * (1.0 - alpha);
    let mix = alpha / coverage;
    for i in 0..3 {
        pixel[i] = (color[i] as f64 * mix + pixel[i] as f64 * (1.0 - mix)).round() as u8;
    }
    if let Some(a) = pixel.get_mut(3) {
        *a = (coverage * 255.0).round() as u8;
    }
}

fn paint_segment_aa(
    img: &mut Surface,
    width: u32,
    height: u32,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    color: [u8; 3],
    radius: f64,
) {
    let r = radius.max(0.5);
    let pad = r + 0.75 + 1.0;
    let minx = (x0.min(x1) - pad).floor() as i32;
    let maxx = (x0.max(x1) + pad).ceil() as i32;
    let miny = (y0.min(y1) - pad).floor() as i32;
    let maxy = (y0.max(y1) + pad).ceil() as i32;
    let w = width as i32;
    let h = height as i32;
    let x_lo = minx.max(0);
    let x_hi = maxx.min(w - 1);
    let y_lo = miny.max(0);
    let y_hi = maxy.min(h - 1);
    if x_lo > x_hi || y_lo > y_hi {
        return;
    }
    for py in y_lo..=y_hi {
        for px in x_lo..=x_hi {
            // Distance from pixel center to the segment.
            let d2 = dist_to_segment_sq(px as f64 + 0.5, py as f64 + 0.5, x0, y0, x1, y1);
            let cov = stroke_coverage(d2.sqrt(), r);
            blend_pixel(img, width, height, px, py, color, cov);
        }
    }
}

/// Rasterize common-path centerlines with per-segment gradient colors.
pub fn rasterize_paths(
    polylines: &[Vec<[f64; 2]>],
    node_weights: &[Vec<f64>],
    path_counts: &[u32],
    bounds: Bounds,
    width: u32,
    height: u32,
    gradient: &Gradient,
    fill: impl Into<Option<[u8; 3]>>,
    min_line_width: f64,
    max_line_width: f64,
    width_full_at: f64,
    antialias: bool,
) -> (Vec<u8>, f64) {
    let size = width as usize * height as usize;
    let mut img = match fill.into() {
        Some(rgb) => Surface { pixels: rgb.repeat(size), channels: 3 },
        None => Surface { pixels: vec![0; size * 4], channels: 4 },
    };

    let mut segs = segments_from_paths(polylines, node_weights, path_counts);
    if segs.is_empty() {
        return (img.pixels, 1.0);
    }
    let data_max = segs.iter().map(|s| s.weight).fold(1.0, f64::max);
    let vmax = if width_full_at > 1.0 {
        width_full_at
    } else {
        data_max
    };
    segs.sort_by(|a, b| a.weight.partial_cmp(&b.weight).unwrap_or(std::cmp::Ordering::Equal));

    let min_w = min_line_width.max(0.5);
    let max_w = max_line_width.max(min_w);

    for seg in segs {
        let t = path_counts_to_t(seg.weight, vmax);
        let color = gradient.eval_u8(t, 1.0);
        let stroke = min_w + t * (max_w - min_w);
        let radius = stroke * 0.5;
        if antialias {
            let (x0, y0) = bounds.pixel_f(seg.a[0], seg.a[1], width, height);
            let (x1, y1) = bounds.pixel_f(seg.b[0], seg.b[1], width, height);
            let pad = radius + 0.75 + 1.0;
            let minx = x0.min(x1);
            let maxx = x0.max(x1);
            let miny = y0.min(y1);
            let maxy = y0.max(y1);
            if maxx < -pad
                || minx > width as f64 + pad
                || maxy < -pad
                || miny > height as f64 + pad
            {
                continue;
            }
            paint_segment_aa(&mut img, width, height, x0, y0, x1, y1, color, radius);
        } else {
            let (x0, y0) = bounds.pixel(seg.a[0], seg.a[1], width, height);
            let (x1, y1) = bounds.pixel(seg.b[0], seg.b[1], width, height);
            let pad = radius.ceil() as i32 + 1;
            let minx = x0.min(x1);
            let maxx = x0.max(x1);
            let miny = y0.min(y1);
            let maxy = y0.max(y1);
            if maxx < -pad || minx > width as i32 + pad || maxy < -pad || miny > height as i32 + pad
            {
                continue;
            }
            for (x, y) in bresenham(x0, y0, x1, y1) {
                paint_brush(&mut img, width, height, x, y, color, radius);
            }
        }
    }
    (img.pixels, vmax)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo::Bounds;
    use crate::gradient::Gradient;

    #[test]
    fn antialias_softens_diagonal_edges() {
        let bounds = Bounds {
            ul_lat: 1.0,
            ul_lon: 0.0,
            br_lat: 0.0,
            br_lon: 1.0,
        };
        let poly = vec![vec![[0.2, 0.2], [0.8, 0.8]]];
        let weights = vec![vec![2.0, 2.0]];
        let counts = vec![2u32];
        let gradient = Gradient::preset("temp").unwrap();
        let (hard, _) = rasterize_paths(
            &poly,
            &weights,
            &counts,
            bounds,
            64,
            64,
            &gradient,
            [0, 0, 0],
            1.0,
            1.0,
            0.0,
            false,
        );
        let (soft, _) = rasterize_paths(
            &poly,
            &weights,
            &counts,
            bounds,
            64,
            64,
            &gradient,
            [0, 0, 0],
            1.0,
            1.0,
            0.0,
            true,
        );
        let hard_mid = hard.chunks_exact(3).filter(|p| p.iter().any(|&c| c > 0 && c < 255)).count();
        let soft_mid = soft.chunks_exact(3).filter(|p| p.iter().any(|&c| c > 0 && c < 255)).count();
        assert!(
            soft_mid > hard_mid,
            "AA should produce intermediate edge pixels ({soft_mid} vs {hard_mid})"
        );
    }
}
