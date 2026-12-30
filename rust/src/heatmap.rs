//! Point-density heatmap from GPS coordinates (heatmap_art.ipynb).

use crate::geo::Bounds;

/// Precomputed Gaussian kernel matching the notebook:
/// `size = sigma * 3`; `np.arange(-size, size)`.
struct Kernel {
    values: Vec<f64>,
    n: i32,
    size: i32,
}

fn gaussian_kernel(sigma: f64) -> Kernel {
    let sigma = sigma.max(0.1);
    let size_f = sigma * 3.0;
    let mut xs = Vec::new();
    let mut v = -size_f;
    while v < size_f {
        xs.push(v);
        v += 1.0;
    }
    if xs.is_empty() {
        xs.push(0.0);
    }
    let n = xs.len();
    let two_s2 = 2.0 * sigma * sigma;
    let mut values = vec![0.0; n * n];
    for (iy, &y) in xs.iter().enumerate() {
        for (ix, &x) in xs.iter().enumerate() {
            values[iy * n + ix] = (-(x * x + y * y) / two_s2).exp();
        }
    }
    Kernel {
        values,
        n: n as i32,
        size: size_f as i32,
    }
}

fn add_gaussian(img: &mut [f64], width: i32, height: i32, x0: i32, y0: i32, kernel: &Kernel) {
    let size = kernel.size;
    let x_min = (x0 - size).max(0);
    let x_max = (x0 + size).min(width);
    let y_min = (y0 - size).max(0);
    let y_max = (y0 + size).min(height);
    if x_min >= x_max || y_min >= y_max {
        return;
    }
    let gx_min = x_min - (x0 - size);
    let gy_min = y_min - (y0 - size);
    for y in y_min..y_max {
        let gy = gy_min + (y - y_min);
        if gy < 0 || gy >= kernel.n {
            continue;
        }
        let row = (y as usize) * (width as usize);
        let krow = (gy as usize) * (kernel.n as usize);
        for x in x_min..x_max {
            let gx = gx_min + (x - x_min);
            if gx < 0 || gx >= kernel.n {
                continue;
            }
            img[row + x as usize] += kernel.values[krow + gx as usize];
        }
    }
}

/// Splat points into a density grid and return 0–255 values after `clip(grid * scale)`.
pub fn render_density(
    points: &[[f64; 2]],
    bounds: Bounds,
    width: u32,
    height: u32,
    sigma: f64,
    intensity_scale: f64,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut grid = vec![0.0f64; w * h];
    let kernel = gaussian_kernel(sigma);
    let wi = width as i32;
    let hi = height as i32;

    for [lat, lon] in points {
        if !bounds.contains(*lat, *lon) {
            continue;
        }
        if let Some((x, y)) = bounds.latlon_to_pixel(*lat, *lon, width, height, true) {
            add_gaussian(&mut grid, wi, hi, x, y, &kernel);
        }
    }

    let scale = intensity_scale.max(0.0);
    grid.into_iter()
        .map(|v| (v * scale).clamp(0.0, 255.0).round() as u8)
        .collect()
}
