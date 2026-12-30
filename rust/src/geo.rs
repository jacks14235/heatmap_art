//! Geographic helpers shared by the heatmap and common-path pipelines.
//! Ported from `path_joining.py` / `heatmap_art.ipynb`.

pub const METERS_PER_DEG_LAT: f64 = 69.0 * 1609.344;
pub const MILES_PER_DEG_LAT: f64 = 69.0;

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub ul_lat: f64,
    pub ul_lon: f64,
    pub br_lat: f64,
    pub br_lon: f64,
}

impl Bounds {
    pub fn from_ul_miles(ul_lat: f64, ul_lon: f64, miles: f64) -> Self {
        let miles_per_deg_lon = MILES_PER_DEG_LAT * ul_lat.to_radians().cos();
        let delta_lat = miles / MILES_PER_DEG_LAT;
        let delta_lon = miles / miles_per_deg_lon;
        Self {
            ul_lat,
            ul_lon,
            br_lat: ul_lat - delta_lat,
            br_lon: ul_lon + delta_lon,
        }
    }

    pub fn from_corners(ul_lat: f64, ul_lon: f64, br_lat: f64, br_lon: f64) -> Self {
        Self {
            ul_lat: ul_lat.max(br_lat),
            ul_lon: ul_lon.min(br_lon),
            br_lat: ul_lat.min(br_lat),
            br_lon: ul_lon.max(br_lon),
        }
    }

    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        self.ul_lat > lat && lat >= self.br_lat && self.ul_lon < lon && lon <= self.br_lon
    }

    /// True when `inner` sits entirely inside this box (zoom-in).
    pub fn contains_bounds(&self, inner: &Bounds) -> bool {
        const EPS: f64 = 1e-12;
        self.ul_lat + EPS >= inner.ul_lat
            && self.br_lat - EPS <= inner.br_lat
            && self.ul_lon - EPS <= inner.ul_lon
            && self.br_lon + EPS >= inner.br_lon
    }

    pub fn latlon_to_pixel(
        &self,
        lat: f64,
        lon: f64,
        width: u32,
        height: u32,
        clamp: bool,
    ) -> Option<(i32, i32)> {
        let x = (lon - self.ul_lon) / (self.br_lon - self.ul_lon) * width as f64;
        let y = (self.ul_lat - lat) / (self.ul_lat - self.br_lat) * height as f64;
        if clamp {
            let xi = x.max(0.0).min((width - 1) as f64) as i32;
            let yi = y.max(0.0).min((height - 1) as f64) as i32;
            Some((xi, yi))
        } else if x < 0.0 || y < 0.0 || x >= width as f64 || y >= height as f64 {
            None
        } else {
            Some((x as i32, y as i32))
        }
    }

    /// Pixel coords that may fall outside the image (for stroking across a crop).
    pub fn pixel(&self, lat: f64, lon: f64, width: u32, height: u32) -> (i32, i32) {
        let (x, y) = self.pixel_f(lat, lon, width, height);
        (x as i32, y as i32)
    }

    pub fn pixel_f(&self, lat: f64, lon: f64, width: u32, height: u32) -> (f64, f64) {
        let x = (lon - self.ul_lon) / (self.br_lon - self.ul_lon) * width as f64;
        let y = (self.ul_lat - lat) / (self.ul_lat - self.br_lat) * height as f64;
        (x, y)
    }
}

/// Named crops matching `path_joining.py` / the heatmap notebook.
pub fn named_region(name: &str) -> Option<(f64, f64, f64)> {
    match name.trim().to_ascii_lowercase().as_str() {
        "princeton" => Some((40.430217, -74.767882, 12.0)),
        "boulder" => Some((40.111741, -105.365283, 20.0)),
        "boulder2" => Some((40.167741, -105.650283, 30.0)),
        "duke" => Some((36.031007, -79.014064, 7.0)),
        "mendham" => Some((40.896692, -74.845338, 25.0)),
        "mendham2" => Some((40.886692, -74.715338, 15.0)),
        "parkcity" => Some((40.748435, -111.570050, 10.0)),
        "us" => Some((49.921607, -126.647587, 3000.0)),
        _ => None,
    }
}

pub fn region_names() -> &'static [&'static str] {
    &[
        "princeton",
        "boulder",
        "boulder2",
        "duke",
        "mendham",
        "mendham2",
        "parkcity",
        "us",
    ]
}

pub fn bounds_from_points(points: impl Iterator<Item = [f64; 2]>, padding_frac: f64) -> Option<Bounds> {
    let mut min_lat = f64::INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    let mut min_lon = f64::INFINITY;
    let mut max_lon = f64::NEG_INFINITY;
    let mut any = false;
    for [lat, lon] in points {
        if !lat.is_finite() || !lon.is_finite() {
            continue;
        }
        any = true;
        min_lat = min_lat.min(lat);
        max_lat = max_lat.max(lat);
        min_lon = min_lon.min(lon);
        max_lon = max_lon.max(lon);
    }
    if !any {
        return None;
    }
    let lat_span = (max_lat - min_lat).max(1e-4);
    let lon_span = (max_lon - min_lon).max(1e-4);
    let pad_lat = lat_span * padding_frac;
    let pad_lon = lon_span * padding_frac;
    Some(Bounds {
        ul_lat: max_lat + pad_lat,
        ul_lon: min_lon - pad_lon,
        br_lat: min_lat - pad_lat,
        br_lon: max_lon + pad_lon,
    })
}

pub fn origin_from_tracks(tracks: &[Vec<[f64; 2]>]) -> Option<(f64, f64)> {
    let mut slat = 0.0;
    let mut slon = 0.0;
    let mut n = 0.0;
    for track in tracks {
        for [lat, lon] in track {
            slat += lat;
            slon += lon;
            n += 1.0;
        }
    }
    if n < 1.0 {
        None
    } else {
        Some((slat / n, slon / n))
    }
}

pub fn latlon_to_xy(lat: f64, lon: f64, origin_lat: f64, origin_lon: f64) -> [f64; 2] {
    let cos_lat = origin_lat.to_radians().cos();
    let x = (lon - origin_lon) * METERS_PER_DEG_LAT * cos_lat;
    let y = (lat - origin_lat) * METERS_PER_DEG_LAT;
    [x, y]
}

pub fn xy_to_latlon(x: f64, y: f64, origin_lat: f64, origin_lon: f64) -> [f64; 2] {
    let cos_lat = origin_lat.to_radians().cos();
    let lon = origin_lon + x / (METERS_PER_DEG_LAT * cos_lat);
    let lat = origin_lat + y / METERS_PER_DEG_LAT;
    [lat, lon]
}

pub fn track_arclength(xy: &[[f64; 2]]) -> Vec<f64> {
    let mut s = vec![0.0; xy.len()];
    for i in 1..xy.len() {
        let dx = xy[i][0] - xy[i - 1][0];
        let dy = xy[i][1] - xy[i - 1][1];
        s[i] = s[i - 1] + (dx * dx + dy * dy).sqrt();
    }
    s
}

pub fn resample_track(xy: &[[f64; 2]], spacing: f64) -> Vec<[f64; 2]> {
    if xy.len() < 2 || spacing <= 0.0 {
        return xy.to_vec();
    }
    let s = track_arclength(xy);
    let total = *s.last().unwrap_or(&0.0);
    if total < spacing {
        return xy.to_vec();
    }
    let mut targets = Vec::new();
    let mut t = 0.0;
    while t < total {
        targets.push(t);
        t += spacing;
    }
    if targets.last().copied().unwrap_or(0.0) < total {
        targets.push(total);
    }
    targets
        .into_iter()
        .map(|target| {
            let mut i = 0;
            while i + 1 < s.len() && s[i + 1] < target {
                i += 1;
            }
            let i = i.min(s.len() - 2);
            let span = (s[i + 1] - s[i]).max(1e-12);
            let u = (target - s[i]) / span;
            [
                xy[i][0] + (xy[i + 1][0] - xy[i][0]) * u,
                xy[i][1] + (xy[i + 1][1] - xy[i][1]) * u,
            ]
        })
        .collect()
}

pub fn filter_tracks_to_bounds(tracks: &[Vec<[f64; 2]>], bounds: Bounds, min_points: usize) -> Vec<Vec<[f64; 2]>> {
    tracks
        .iter()
        .filter_map(|track| {
            let kept: Vec<[f64; 2]> = track
                .iter()
                .copied()
                .filter(|p| bounds.contains(p[0], p[1]))
                .collect();
            if kept.len() >= min_points {
                Some(kept)
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn princeton_contains_campus() {
        let (lat, lon, miles) = named_region("princeton").unwrap();
        let b = Bounds::from_ul_miles(lat, lon, miles);
        assert!(b.contains(40.35, -74.66));
        assert!(!b.contains(41.0, -74.66));
        let inner = Bounds::from_ul_miles(lat - 0.02, lon + 0.02, 2.0);
        assert!(b.contains_bounds(&inner));
        assert!(!inner.contains_bounds(&b));
    }
}
