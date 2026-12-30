//! Diagnostic for common-path joining/merging.
//!
//! Usage: cargo run --release --example diag_join -- <region> [match_radius] [merge_radius] [min_coverage] [min_stretch] [spacing] [min_cos]

use std::collections::HashMap;
use std::fs;
use std::io::Write;

use fitcoords::geo::{self, Bounds};
use fitcoords::path_joining::{self, CommonPath};
use fitcoords::pipeline;

const ZIP: &str = "../export_59042520.zip";

fn cache_path(region: &str) -> String {
    format!("/tmp/heatmap_tracks_{region}.bin")
}

fn write_tracks(path: &str, tracks: &[Vec<[f64; 2]>]) {
    let mut f = fs::File::create(path).unwrap();
    f.write_all(&(tracks.len() as u64).to_le_bytes()).unwrap();
    for t in tracks {
        f.write_all(&(t.len() as u64).to_le_bytes()).unwrap();
        for p in t {
            f.write_all(&p[0].to_le_bytes()).unwrap();
            f.write_all(&p[1].to_le_bytes()).unwrap();
        }
    }
}

fn read_tracks(path: &str) -> Option<Vec<Vec<[f64; 2]>>> {
    let data = fs::read(path).ok()?;
    let mut off = 0usize;
    let take = |off: &mut usize, n: usize, data: &[u8]| -> Vec<u8> {
        let s = data[*off..*off + n].to_vec();
        *off += n;
        s
    };
    let n = u64::from_le_bytes(take(&mut off, 8, &data).try_into().unwrap()) as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let m = u64::from_le_bytes(take(&mut off, 8, &data).try_into().unwrap()) as usize;
        let mut t = Vec::with_capacity(m);
        for _ in 0..m {
            let a = f64::from_le_bytes(take(&mut off, 8, &data).try_into().unwrap());
            let b = f64::from_le_bytes(take(&mut off, 8, &data).try_into().unwrap());
            t.push([a, b]);
        }
        out.push(t);
    }
    Some(out)
}

fn load_region_tracks(region: &str, bounds: Bounds) -> Vec<Vec<[f64; 2]>> {
    let cp = cache_path(region);
    if let Some(t) = read_tracks(&cp) {
        eprintln!("cache hit: {} tracks", t.len());
        return t;
    }
    eprintln!("loading zip…");
    let bytes = fs::read(ZIP).expect("zip");
    let ds = pipeline::load_tracks_from_zip(&bytes, |m| eprintln!("  {m}")).unwrap();
    let owned: Vec<Vec<[f64; 2]>> = ds.tracks.iter().map(|t| t.points.clone()).collect();
    let filtered = geo::filter_tracks_to_bounds(&owned, bounds, 2);
    eprintln!("{} tracks in region", filtered.len());
    write_tracks(&cp, &filtered);
    filtered
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn nodes_xy(p: &CommonPath) -> Vec<[f64; 2]> {
    p.nodes.iter().map(|n| [n.x, n.y]).collect()
}

fn headings(pts: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = pts.len();
    let mut h = vec![[0.0, 0.0]; n];
    if n < 2 {
        return h;
    }
    for i in 0..n - 1 {
        let dx = pts[i + 1][0] - pts[i][0];
        let dy = pts[i + 1][1] - pts[i][1];
        let d = (dx * dx + dy * dy).sqrt().max(1e-9);
        h[i] = [dx / d, dy / d];
    }
    h[n - 1] = h[n - 2];
    h
}

fn compat(a: [f64; 2], b: [f64; 2], min_cos: f64) -> bool {
    let na = (a[0] * a[0] + a[1] * a[1]).sqrt();
    let nb = (b[0] * b[0] + b[1] * b[1]).sqrt();
    if na < 1e-9 || nb < 1e-9 {
        return true;
    }
    ((a[0] * b[0] + a[1] * b[1]) / (na * nb)).abs() >= min_cos
}

/// Uniform-grid index over a point set for radius queries.
struct Grid {
    cell: f64,
    buckets: HashMap<(i32, i32), Vec<usize>>,
}

impl Grid {
    fn new(pts: &[[f64; 2]], cell: f64) -> Self {
        let cell = cell.max(1.0);
        let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, p) in pts.iter().enumerate() {
            let k = ((p[0] / cell).floor() as i32, (p[1] / cell).floor() as i32);
            buckets.entry(k).or_default().push(i);
        }
        Self { cell, buckets }
    }

    fn near(&self, p: [f64; 2]) -> Vec<usize> {
        let (cx, cy) = ((p[0] / self.cell).floor() as i32, (p[1] / self.cell).floor() as i32);
        let mut out = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(v) = self.buckets.get(&(cx + dx, cy + dy)) {
                    out.extend_from_slice(v);
                }
            }
        }
        out
    }
}

/// Fraction of `q` nodes within `r` of some `t` node (optionally heading-gated).
fn coverage(q: &CommonPath, t: &CommonPath, r: f64, min_cos: Option<f64>) -> f64 {
    let qp = nodes_xy(q);
    let tp = nodes_xy(t);
    if qp.is_empty() || tp.is_empty() {
        return 0.0;
    }
    let qh = headings(&qp);
    let th = headings(&tp);
    let grid = Grid::new(&tp, r);
    let mut hit = 0usize;
    for (i, a) in qp.iter().enumerate() {
        let ok = grid.near(*a).into_iter().any(|j| {
            dist(*a, tp[j]) <= r && min_cos.is_none_or(|c| compat(qh[i], th[j], c))
        });
        if ok {
            hit += 1;
        }
    }
    hit as f64 / qp.len() as f64
}

fn length_m(p: &CommonPath) -> f64 {
    let pts = nodes_xy(p);
    pts.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// Fraction of nodes that come within `r` of a non-adjacent node of the same
/// path — i.e. how much the centerline doubles back on itself.
fn self_overlap(p: &CommonPath, r: f64, min_gap: usize) -> f64 {
    let pts = nodes_xy(p);
    if pts.len() < 3 {
        return 0.0;
    }
    let grid = Grid::new(&pts, r);
    let mut hit = 0usize;
    for i in 0..pts.len() {
        let folded = grid.near(pts[i]).into_iter().any(|j| {
            (j as isize - i as isize).unsigned_abs() > min_gap && dist(pts[i], pts[j]) <= r
        });
        if folded {
            hit += 1;
        }
    }
    hit as f64 / pts.len() as f64
}

/// Count nodes that stick out as a hairpin spike: a sharp reversal at the node
/// combined with a large excursion off the line joining its neighbours.
fn spike_stats(paths: &[CommonPath], min_excursion: f64) -> (usize, usize, f64) {
    let mut spikes = 0usize;
    let mut nodes = 0usize;
    let mut worst = 0.0f64;
    for p in paths {
        let pts = nodes_xy(p);
        nodes += pts.len();
        for w in pts.windows(3) {
            let (a, b, c) = (w[0], w[1], w[2]);
            let (v1x, v1y) = (b[0] - a[0], b[1] - a[1]);
            let (v2x, v2y) = (c[0] - b[0], c[1] - b[1]);
            let n1 = (v1x * v1x + v1y * v1y).sqrt();
            let n2 = (v2x * v2x + v2y * v2y).sqrt();
            if n1 < 1e-9 || n2 < 1e-9 {
                continue;
            }
            let cos = (v1x * v2x + v1y * v2y) / (n1 * n2);
            if cos > -0.5 {
                continue;
            }
            // Height of b above the chord a->c.
            let (cx, cy) = (c[0] - a[0], c[1] - a[1]);
            let chord = (cx * cx + cy * cy).sqrt();
            let excursion = if chord < 1e-9 {
                n1.min(n2)
            } else {
                ((v1x * cy - v1y * cx) / chord).abs()
            };
            let out = n1.min(n2).max(excursion);
            if out >= min_excursion {
                spikes += 1;
                worst = worst.max(out);
            }
        }
    }
    (spikes, nodes, worst)
}

fn bbox(p: &CommonPath) -> (f64, f64, f64, f64) {
    let mut r = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for n in &p.nodes {
        r.0 = r.0.min(n.x);
        r.1 = r.1.min(n.y);
        r.2 = r.2.max(n.x);
        r.3 = r.3.max(n.y);
    }
    r
}

/// Rasterize a path set the same way the real pipeline does, for A/B eyeballing.
fn render(
    paths: &[CommonPath],
    bounds: Bounds,
    olat: f64,
    olon: f64,
    out: &str,
) {
    let polylines: Vec<Vec<[f64; 2]>> = paths
        .iter()
        .map(|p| {
            p.nodes
                .iter()
                .map(|n| geo::xy_to_latlon(n.x, n.y, olat, olon))
                .collect()
        })
        .collect();
    let weights: Vec<Vec<f64>> = paths
        .iter()
        .map(|p| p.nodes.iter().map(|n| n.weight).collect())
        .collect();
    let counts: Vec<u32> = paths.iter().map(|p| p.track_count).collect();
    let gradient = fitcoords::gradient::Gradient::preset("temp").unwrap();
    let (rgb, _) = fitcoords::raster::rasterize_paths(
        &polylines,
        &weights,
        &counts,
        bounds,
        2048,
        2048,
        &gradient,
        [0, 0, 0],
        1.0,
        4.0,
        100.0,
        true,
    );
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, 2048, 2048);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&rgb).unwrap();
    }
    fs::write(out, &buf).unwrap();
    eprintln!("wrote {out}");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let region = args.first().cloned().unwrap_or_else(|| "mendham".into());
    let g = |i: usize, d: f64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
    let match_radius = g(1, 20.0);
    let merge_radius = g(2, 25.0);
    let min_coverage = g(3, 0.1);
    let min_stretch = g(4, 20.0) as usize;
    let spacing = g(5, 15.0);
    let min_cos = g(6, 0.5);

    let (lat, lon, miles) = geo::named_region(&region).expect("region");
    let bounds = Bounds::from_ul_miles(lat, lon, miles);
    let filtered = load_region_tracks(&region, bounds);

    let (olat, olon) = geo::origin_from_tracks(&filtered).unwrap();
    let tracks_xy: Vec<Vec<[f64; 2]>> = filtered
        .iter()
        .map(|t| {
            let xy: Vec<[f64; 2]> = t
                .iter()
                .map(|p| geo::latlon_to_xy(p[0], p[1], olat, olon))
                .collect();
            geo::resample_track(&xy, spacing)
        })
        .filter(|t| t.len() >= 2)
        .collect();

    println!(
        "region={region} tracks={} match_r={match_radius} merge_r={merge_radius} cov={min_coverage} stretch={min_stretch} spacing={spacing} cos={min_cos}",
        tracks_xy.len()
    );

    let report = |label: &str, ps: &[CommonPath]| {
        let total: f64 = ps.iter().map(length_m).sum();
        let folded: f64 = ps
            .iter()
            .filter(|p| self_overlap(p, merge_radius, 4) > 0.5)
            .map(length_m)
            .sum();
        let (spikes, nodes, worst) = spike_stats(ps, 12.0);
        println!(
            "{label:<22} paths={:<5} total={:>7.0}m  folded={:>5.1}%  spikes={:<5} ({:>4.1}% of nodes, worst {:>5.0}m)",
            ps.len(),
            total,
            100.0 * folded / total.max(1.0),
            spikes,
            100.0 * spikes as f64 / nodes.max(1) as f64,
            worst
        );
    };

    let joined = path_joining::join_common_paths(&tracks_xy, match_radius, min_cos, min_stretch);
    report("joined", &joined);

    let welded = path_joining::weld_overlaps(joined.clone(), merge_radius, min_cos, 0.0, min_stretch);
    report("+ weld", &welded);

    let merged =
        path_joining::merge_parallel_paths(welded, merge_radius, min_cos, min_coverage);
    report("+ merge", &merged);

    let welded_only = path_joining::weld_overlaps(joined.clone(), merge_radius, min_cos, 0.0, min_stretch);
    let old = path_joining::merge_parallel_paths(joined.clone(), merge_radius, min_cos, min_coverage);
    report("(old: merge only)", &old);

    // Where the worst remaining spikes are, so a crop can be aimed at them.
    {
        let mut worst: Vec<(f64, [f64; 2])> = Vec::new();
        for p in &merged {
            let pts = nodes_xy(p);
            for w in pts.windows(3) {
                let (a, b, c) = (w[0], w[1], w[2]);
                let (v1x, v1y) = (b[0] - a[0], b[1] - a[1]);
                let (v2x, v2y) = (c[0] - b[0], c[1] - b[1]);
                let n1 = (v1x * v1x + v1y * v1y).sqrt();
                let n2 = (v2x * v2x + v2y * v2y).sqrt();
                if n1 < 1e-9 || n2 < 1e-9 {
                    continue;
                }
                if (v1x * v2x + v1y * v2y) / (n1 * n2) > -0.5 {
                    continue;
                }
                worst.push((n1.min(n2), b));
            }
        }
        worst.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        println!("\n-- worst remaining spikes --");
        for (h, b) in worst.iter().take(8) {
            let ll = geo::xy_to_latlon(b[0], b[1], olat, olon);
            println!("  {h:>5.0}m at {:.5},{:.5}", ll[0], ll[1]);
        }
    }

    if std::env::var("DIAG_PNG").is_ok() {
        // DIAG_VIEW="ulLat,ulLon,brLat,brLon" renders a zoomed crop instead.
        let view = std::env::var("DIAG_VIEW").ok().and_then(|s| {
            let v: Vec<f64> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
            (v.len() == 4).then(|| Bounds::from_corners(v[0], v[1], v[2], v[3]))
        });
        let b = view.unwrap_or(bounds);
        render(&joined, b, olat, olon, "/tmp/hm/z_raw_join.png");
        render(&old, b, olat, olon, "/tmp/hm/a_old.png");
        render(&welded_only, b, olat, olon, "/tmp/hm/b_weld.png");
        render(&merged, b, olat, olon, "/tmp/hm/c_weld_merge.png");
    }

    // Self-overlap: paths that double back on themselves cannot be fixed by
    // pairwise merging at all.
    let mut folded: Vec<(usize, f64, f64)> = merged
        .iter()
        .enumerate()
        .map(|(i, p)| (i, self_overlap(p, merge_radius, 4), length_m(p)))
        .filter(|(_, f, l)| *f > 0.05 && *l > 100.0)
        .collect();
    folded.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    println!("\n-- self-folded paths (fraction of nodes within {merge_radius}m of a non-adjacent node) --");
    for (i, f, l) in folded.iter().take(15) {
        println!(
            "  path {i}: self_overlap={:.2} len={:.0}m nodes={} tracks={}",
            f,
            l,
            merged[*i].nodes.len(),
            merged[*i].track_count
        );
    }
    let total_len: f64 = merged.iter().map(length_m).sum();
    let folded_len: f64 = folded.iter().map(|(_, _, l)| l).sum();
    println!(
        "  {} folded paths, {:.0}m of {:.0}m total ({:.0}%)",
        folded.len(),
        folded_len,
        total_len,
        100.0 * folded_len / total_len.max(1.0)
    );

    // Surviving near-duplicate pairs after merge.
    println!("\n-- unmerged near-duplicate pairs (cov measured at {merge_radius}m) --");
    let mut pairs = Vec::new();
    for i in 0..merged.len() {
        for j in (i + 1)..merged.len() {
            let (aix, aiy, aax, aay) = bbox(&merged[i]);
            let (bix, biy, bax, bay) = bbox(&merged[j]);
            if aax + merge_radius < bix
                || bax + merge_radius < aix
                || aay + merge_radius < biy
                || bay + merge_radius < aiy
            {
                continue;
            }
            let (li, lj) = (length_m(&merged[i]), length_m(&merged[j]));
            let (si, li_) = if li <= lj { (i, j) } else { (j, i) };
            let cov_s_gated = coverage(&merged[si], &merged[li_], merge_radius, Some(min_cos));
            if cov_s_gated < 0.05 {
                let cov_s_plain = coverage(&merged[si], &merged[li_], merge_radius, None);
                if cov_s_plain < 0.3 {
                    continue;
                }
            }
            let cov_s_plain = coverage(&merged[si], &merged[li_], merge_radius, None);
            let cov_l_gated = coverage(&merged[li_], &merged[si], merge_radius, Some(min_cos));
            let cov_l_plain = coverage(&merged[li_], &merged[si], merge_radius, None);
            pairs.push((
                si,
                li_,
                cov_s_gated,
                cov_s_plain,
                cov_l_gated,
                cov_l_plain,
                length_m(&merged[si]),
                length_m(&merged[li_]),
            ));
        }
    }
    pairs.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap());
    println!("  {} overlapping pairs still separate", pairs.len());
    for (a, b, csg, csp, clg, clp, la, lb) in pairs.iter().take(25) {
        println!(
            "  {a:>4} <-> {b:>4}  cov_short gated={csg:.2} plain={csp:.2} | cov_long gated={clg:.2} plain={clp:.2} | len {la:.0}m / {lb:.0}m"
        );
    }
}
