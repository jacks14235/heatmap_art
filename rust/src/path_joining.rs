//! Common-path extraction from GPS tracks in local meters.
//!
//! Faithful port of the Python `join_common_paths` logic, with a uniform-grid
//! spatial index so nearest-node queries stay fast as path count grows.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct PathNode {
    pub x: f64,
    pub y: f64,
    pub weight: f64,
}

impl PathNode {
    fn new(x: f64, y: f64) -> Self {
        Self { x, y, weight: 1.0 }
    }

    fn absorb(&mut self, x: f64, y: f64, weight: f64) {
        let w = self.weight + weight;
        self.x = (self.x * self.weight + x * weight) / w;
        self.y = (self.y * self.weight + y * weight) / w;
        self.weight = w;
    }
}

#[derive(Clone, Debug)]
pub struct CommonPath {
    pub nodes: Vec<PathNode>,
    pub track_count: u32,
}

impl CommonPath {
    fn from_points(points: &[[f64; 2]]) -> Self {
        let nodes = points.iter().map(|p| PathNode::new(p[0], p[1])).collect();
        Self {
            nodes,
            track_count: 1,
        }
    }

    fn mean_weight(&self) -> f64 {
        if self.nodes.is_empty() {
            return 0.0;
        }
        let sum: f64 = self.nodes.iter().map(|n| n.weight).sum();
        sum / self.nodes.len() as f64
    }

    fn length_m(&self) -> f64 {
        if self.nodes.len() < 2 {
            return 0.0;
        }
        let mut total = 0.0;
        for i in 1..self.nodes.len() {
            let dx = self.nodes[i].x - self.nodes[i - 1].x;
            let dy = self.nodes[i].y - self.nodes[i - 1].y;
            total += (dx * dx + dy * dy).sqrt();
        }
        total
    }
}

/// Uniform grid mapping cell -> (path_idx, node_idx) for fast radius queries.
struct SpatialGrid {
    inv_cell: f64,
    buckets: HashMap<(i32, i32), Vec<(u32, u32)>>,
}

impl SpatialGrid {
    fn new(cell: f64) -> Self {
        Self {
            inv_cell: 1.0 / cell,
            buckets: HashMap::new(),
        }
    }

    fn key(&self, x: f64, y: f64) -> (i32, i32) {
        (
            (x * self.inv_cell).floor() as i32,
            (y * self.inv_cell).floor() as i32,
        )
    }

    fn rebuild(&mut self, paths: &[CommonPath]) {
        self.buckets.clear();
        for (p_i, path) in paths.iter().enumerate() {
            for (n_i, node) in path.nodes.iter().enumerate() {
                let k = self.key(node.x, node.y);
                self.buckets
                    .entry(k)
                    .or_default()
                    .push((p_i as u32, n_i as u32));
            }
        }
    }

    fn candidates(&self, x: f64, y: f64) -> impl Iterator<Item = (u32, u32)> + '_ {
        let (cx, cy) = self.key(x, y);
        let buckets = &self.buckets;
        (-1..=1).flat_map(move |dx| {
            (-1..=1).flat_map(move |dy| {
                buckets
                    .get(&(cx + dx, cy + dy))
                    .into_iter()
                    .flatten()
                    .copied()
            })
        })
    }
}

fn track_headings(xy: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let n = xy.len();
    let mut headings = vec![[0.0, 0.0]; n];
    if n < 2 {
        return headings;
    }
    for i in 0..n - 1 {
        let dx = xy[i + 1][0] - xy[i][0];
        let dy = xy[i + 1][1] - xy[i][1];
        let norm = (dx * dx + dy * dy).sqrt().max(1e-9);
        headings[i] = [dx / norm, dy / norm];
    }
    headings[n - 1] = headings[n - 2];
    headings
}

fn path_headings(path: &CommonPath) -> Vec<[f64; 2]> {
    let pts: Vec<[f64; 2]> = path.nodes.iter().map(|n| [n.x, n.y]).collect();
    track_headings(&pts)
}

/// Cumulative distance along a path, one entry per node.
fn path_arclength(path: &CommonPath) -> Vec<f64> {
    let mut s = vec![0.0; path.nodes.len()];
    for i in 1..path.nodes.len() {
        let dx = path.nodes[i].x - path.nodes[i - 1].x;
        let dy = path.nodes[i].y - path.nodes[i - 1].y;
        s[i] = s[i - 1] + (dx * dx + dy * dy).sqrt();
    }
    s
}

fn heading_compatible(h1: [f64; 2], h2: [f64; 2], min_cos: f64) -> bool {
    let n1 = (h1[0] * h1[0] + h1[1] * h1[1]).sqrt();
    let n2 = (h2[0] * h2[0] + h2[1] * h2[1]).sqrt();
    if n1 < 1e-9 || n2 < 1e-9 {
        return true;
    }
    let cos = (h1[0] * h2[0] + h1[1] * h2[1]) / (n1 * n2);
    cos.abs() >= min_cos
}

fn dist2(ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = ax - bx;
    let dy = ay - by;
    dx * dx + dy * dy
}

fn nearest_node_on_path(
    path: &CommonPath,
    headings: &[[f64; 2]],
    x: f64,
    y: f64,
    heading: [f64; 2],
    match_radius: f64,
    min_cos: f64,
) -> Option<usize> {
    if path.nodes.is_empty() {
        return None;
    }
    let r2 = match_radius * match_radius;
    let mut best_i = None;
    let mut best_d2 = r2;
    for (i, node) in path.nodes.iter().enumerate() {
        let d2 = dist2(node.x, node.y, x, y);
        if d2 > best_d2 {
            continue;
        }
        let h = if i < headings.len() {
            headings[i]
        } else {
            [0.0, 0.0]
        };
        if !heading_compatible(heading, h, min_cos) {
            continue;
        }
        best_d2 = d2;
        best_i = Some(i);
    }
    best_i
}

fn nearest_node_any(
    paths: &[CommonPath],
    path_heads: &[Vec<[f64; 2]>],
    grid: &SpatialGrid,
    x: f64,
    y: f64,
    heading: [f64; 2],
    match_radius: f64,
    min_cos: f64,
    prefer_idx: Option<usize>,
) -> Option<(usize, usize)> {
    if let Some(p_i) = prefer_idx {
        if p_i < paths.len() {
            if let Some(n_i) = nearest_node_on_path(
                &paths[p_i],
                &path_heads[p_i],
                x,
                y,
                heading,
                match_radius,
                min_cos,
            ) {
                return Some((p_i, n_i));
            }
        }
    }

    let r2 = match_radius * match_radius;
    let mut best: Option<(usize, usize, f64)> = None;
    for (p_i, n_i) in grid.candidates(x, y) {
        let p_i = p_i as usize;
        let n_i = n_i as usize;
        if Some(p_i) == prefer_idx {
            continue;
        }
        if p_i >= paths.len() || n_i >= paths[p_i].nodes.len() {
            continue;
        }
        let node = &paths[p_i].nodes[n_i];
        let d2 = dist2(node.x, node.y, x, y);
        if d2 > r2 {
            continue;
        }
        let h = path_heads
            .get(p_i)
            .and_then(|hs| hs.get(n_i).copied())
            .unwrap_or([0.0, 0.0]);
        if !heading_compatible(heading, h, min_cos) {
            continue;
        }
        if best.map_or(true, |(_, _, bd)| d2 < bd) {
            best = Some((p_i, n_i, d2));
        }
    }
    best.map(|(p, n, _)| (p, n))
}

fn stabilize_labels(labels: &mut [i32], min_stretch: usize) {
    let n = labels.len();
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && labels[j] == labels[i] {
            j += 1;
        }
        let run_len = j - i;
        if run_len < min_stretch {
            let left = if i > 0 { Some(labels[i - 1]) } else { None };
            let right = if j < n { Some(labels[j]) } else { None };
            let fill = match (left, right) {
                (Some(l), Some(r)) if l == r => Some(l),
                (Some(l), None) => Some(l),
                (Some(l), Some(_)) if run_len == 1 => Some(l),
                (_, Some(r)) => Some(r),
                _ => None,
            };
            if let Some(v) = fill {
                for slot in &mut labels[i..j] {
                    *slot = v;
                }
            }
        }
        i = j;
    }
}

fn absorb_into_path(
    path: &mut CommonPath,
    points: &[[f64; 2]],
    headings: &[[f64; 2]],
    match_radius: f64,
    min_cos: f64,
) {
    let path_h = path_headings(path);
    for (idx, p) in points.iter().enumerate() {
        let heading = headings.get(idx).copied().unwrap_or([0.0, 0.0]);
        if let Some(n_i) =
            nearest_node_on_path(path, &path_h, p[0], p[1], heading, match_radius, min_cos)
        {
            path.nodes[n_i].absorb(p[0], p[1], 1.0);
        } else if !path.nodes.is_empty() {
            let mut best = 0usize;
            let mut best_d2 = f64::INFINITY;
            for (i, node) in path.nodes.iter().enumerate() {
                let d2 = dist2(node.x, node.y, p[0], p[1]);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = i;
                }
            }
            // Bounded like `absorb_path_into`: without a limit, a scrap hundreds
            // of metres away drags its nearest node off the road as a long spike.
            if best_d2 <= (match_radius * 2.0).powi(2) {
                path.nodes[best].absorb(p[0], p[1], 0.5);
            }
        }
    }
    path.track_count += 1;
}

/// Merge resampled tracks (local meters) into averaged common paths.
pub fn join_common_paths(
    tracks: &[Vec<[f64; 2]>],
    match_radius: f64,
    min_heading_cos: f64,
    min_stretch: usize,
) -> Vec<CommonPath> {
    let mut paths: Vec<CommonPath> = Vec::new();
    let mut grid = SpatialGrid::new(match_radius.max(1.0));

    for track in tracks {
        if track.len() < 2 {
            continue;
        }
        let headings = track_headings(track);
        let n = track.len();

        // Refresh index + path headings for this labeling pass
        grid.rebuild(&paths);
        let path_heads: Vec<Vec<[f64; 2]>> = paths.iter().map(path_headings).collect();

        let mut labels = vec![-1i32; n];
        let mut prefer: Option<usize> = None;
        for i in 0..n {
            let hit = nearest_node_any(
                &paths,
                &path_heads,
                &grid,
                track[i][0],
                track[i][1],
                headings[i],
                match_radius,
                min_heading_cos,
                prefer,
            );
            if let Some((p_i, _)) = hit {
                labels[i] = p_i as i32;
                prefer = Some(p_i);
            } else {
                prefer = None;
            }
        }

        stabilize_labels(&mut labels, min_stretch);

        let mut i = 0;
        while i < n {
            let lab = labels[i];
            let mut j = i + 1;
            while j < n && labels[j] == lab {
                j += 1;
            }
            let stretch = &track[i..j];
            let stretch_h = &headings[i..j];

            if lab >= 0 {
                let p_i = lab as usize;
                if p_i < paths.len() {
                    absorb_into_path(
                        &mut paths[p_i],
                        stretch,
                        stretch_h,
                        match_radius,
                        min_heading_cos,
                    );
                }
            } else if stretch.len() >= min_stretch || paths.is_empty() {
                paths.push(CommonPath::from_points(stretch));
            } else {
                // Short unmatched scrap — fold into nearest existing path
                let mid = stretch[stretch.len() / 2];
                let mut nearest = 0usize;
                let mut best = f64::INFINITY;
                for (p_i, path) in paths.iter().enumerate() {
                    for node in &path.nodes {
                        let d2 = dist2(node.x, node.y, mid[0], mid[1]);
                        if d2 < best {
                            best = d2;
                            nearest = p_i;
                        }
                    }
                }
                absorb_into_path(
                    &mut paths[nearest],
                    stretch,
                    stretch_h,
                    match_radius * 2.0,
                    min_heading_cos,
                );
            }
            i = j;
        }
    }

    paths
}

/// Separate the samples used to position the centerline from the number of
/// passes used to color it. Around bends several samples from one pass may
/// land on a single node, while the next node gets skipped entirely.
pub fn count_passes(paths: &mut [CommonPath], tracks: &[Vec<[f64; 2]>], radius: f64, min_cos: f64) {
    let mut grid = SpatialGrid::new(radius.max(1.0));
    grid.rebuild(paths);
    let headings: Vec<_> = paths.iter().map(path_headings).collect();
    let mut last_seen: Vec<_> = paths
        .iter()
        .map(|p| vec![f64::NEG_INFINITY; p.nodes.len()])
        .collect();
    for path in &mut *paths {
        for node in &mut path.nodes {
            node.weight = 0.0;
        }
    }

    // While traversing the matching circle, repeated hits on the same node
    // count once. A later return along the road still counts independently.
    let diameter = 2.0 * radius;
    let mut distance = 0.0;
    for track in tracks {
        // Separate activities without clearing every node for each new track.
        distance += diameter + 1.0;
        let mut previous: Option<(usize, usize, f64)> = None;
        for (i, (&[x, y], heading)) in track.iter().zip(track_headings(track)).enumerate() {
            if i > 0 {
                distance += dist2(x, y, track[i - 1][0], track[i - 1][1]).sqrt();
            }
            let Some((p, n)) = nearest_node_any(
                paths, &headings, &grid, x, y, heading, radius, min_cos, None,
            ) else {
                continue;
            };

            // Fill skipped nodes on a continuous passage, never a jump across
            // a switchback or a long excursion away from this road.
            let mut range = n..=n;
            if let Some((q, m, at)) = previous {
                let traveled = distance - at;
                // Allow the same lateral drift as welding, plus the distance
                // run since the last match. Check every intervening point.
                let reach2 = (radius * WELD_STICKY + traveled).powi(2);
                if p == q
                    && m != n
                    && traveled <= diameter
                    && paths[p].nodes[m.min(n) + 1..m.max(n)]
                        .iter()
                        .all(|node| dist2(node.x, node.y, x, y) <= reach2)
                {
                    range = if m < n { m + 1..=n } else { n..=m - 1 };
                }
            }
            for k in range {
                if distance - last_seen[p][k] > diameter {
                    paths[p].nodes[k].weight += 1.0;
                }
                last_seen[p][k] = distance;
            }
            previous = Some((p, n, distance));
        }
    }

    // Unmatched endpoints and bridge nodes still represent one traversal.
    for path in paths {
        for node in &mut path.nodes {
            node.weight = node.weight.max(1.0);
        }
    }
}

pub fn filter_paths(
    paths: Vec<CommonPath>,
    min_track_count: u32,
    min_length_m: f64,
    min_mean_weight: f64,
) -> Vec<CommonPath> {
    paths
        .into_iter()
        .filter(|p| {
            p.track_count >= min_track_count
                && p.length_m() >= min_length_m
                && p.mean_weight() >= min_mean_weight
        })
        .collect()
}

/// Fraction of `query` nodes that lie on `target` within `radius` (heading-aware).
fn path_coverage(
    query: &CommonPath,
    target: &CommonPath,
    radius: f64,
    min_cos: f64,
) -> f64 {
    if query.nodes.is_empty() || target.nodes.is_empty() {
        return 0.0;
    }
    let q_h = path_headings(query);
    let t_h = path_headings(target);
    let mut matched = 0usize;
    for (i, node) in query.nodes.iter().enumerate() {
        let heading = q_h.get(i).copied().unwrap_or([0.0, 0.0]);
        if nearest_node_on_path(target, &t_h, node.x, node.y, heading, radius, min_cos).is_some()
        {
            matched += 1;
        }
    }
    matched as f64 / query.nodes.len() as f64
}

fn should_merge_parallel(
    a: &CommonPath,
    b: &CommonPath,
    merge_radius: f64,
    min_cos: f64,
    min_coverage: f64,
) -> bool {
    let (shorter, longer) = if a.length_m() <= b.length_m() {
        (a, b)
    } else {
        (b, a)
    };
    // Shorter must mostly lie on the longer; also require the longer to have
    // meaningful overlap so we don't suck a short spur into a distant road.
    let cov_short = path_coverage(shorter, longer, merge_radius, min_cos);
    if cov_short < min_coverage {
        return false;
    }
    // A fraction alone is not enough: a 5-node fragment that merely touches a
    // road at one node scores 0.2, and merging would delete the whole fragment.
    // Insist the overlap is long in absolute terms too.
    let shared_m = cov_short * shorter.length_m();
    if shared_m < merge_radius * 4.0 {
        return false;
    }
    let cov_long = path_coverage(longer, shorter, merge_radius, min_cos);
    // At least some reciprocal overlap (or the shorter is tiny relative to longer)
    cov_long >= (min_coverage * 0.25).min(0.15)
        || shorter.length_m() < longer.length_m() * 0.35
}

fn absorb_path_into(keeper: &mut CommonPath, other: &CommonPath, merge_radius: f64, min_cos: f64) {
    let keeper_h = path_headings(keeper);
    let other_h = path_headings(other);
    for (i, node) in other.nodes.iter().enumerate() {
        let heading = other_h.get(i).copied().unwrap_or([0.0, 0.0]);
        if let Some(n_i) = nearest_node_on_path(
            keeper,
            &keeper_h,
            node.x,
            node.y,
            heading,
            merge_radius,
            min_cos,
        ) {
            keeper.nodes[n_i].absorb(node.x, node.y, node.weight);
        } else if !keeper.nodes.is_empty() {
            let mut best = 0usize;
            let mut best_d2 = f64::INFINITY;
            for (j, kn) in keeper.nodes.iter().enumerate() {
                let d2 = dist2(kn.x, kn.y, node.x, node.y);
                if d2 < best_d2 {
                    best_d2 = d2;
                    best = j;
                }
            }
            // Only pull if reasonably close (2× merge radius)
            if best_d2.sqrt() <= merge_radius * 2.0 {
                keeper.nodes[best].absorb(node.x, node.y, node.weight * 0.5);
            }
        }
    }
    keeper.track_count = keeper.track_count.saturating_add(other.track_count);
}

/// Union-find parent with path compression.
fn uf_find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

fn uf_union(parent: &mut [usize], rank: &mut [u8], a: usize, b: usize) {
    let mut ra = uf_find(parent, a);
    let mut rb = uf_find(parent, b);
    if ra == rb {
        return;
    }
    if rank[ra] < rank[rb] {
        std::mem::swap(&mut ra, &mut rb);
    }
    parent[rb] = ra;
    if rank[ra] == rank[rb] {
        rank[ra] = rank[ra].saturating_add(1);
    }
}

/// Merge centerlines that run parallel and close for most of the shorter path.
///
/// This is the post-pass that `match_radius` alone cannot do: once two parallel
/// paths exist, later tracks oscillate between them instead of fusing them.
///
/// `merge_radius <= 0` disables merging. `min_coverage` is the fraction of the
/// shorter path that must land on the longer (default ~0.5).
pub fn merge_parallel_paths(
    paths: Vec<CommonPath>,
    merge_radius: f64,
    min_heading_cos: f64,
    min_coverage: f64,
) -> Vec<CommonPath> {
    if paths.len() < 2 || merge_radius <= 0.0 {
        return paths;
    }
    let min_coverage = min_coverage.clamp(0.05, 1.0);
    let n = paths.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let mut rank = vec![0u8; n];

    // Spatial prefilter: only compare paths whose bboxes are within merge_radius
    let mut bbs: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(n); // minx,miny,maxx,maxy
    for p in &paths {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for node in &p.nodes {
            min_x = min_x.min(node.x);
            min_y = min_y.min(node.y);
            max_x = max_x.max(node.x);
            max_y = max_y.max(node.y);
        }
        bbs.push((min_x, min_y, max_x, max_y));
    }

    let pad = merge_radius;
    for i in 0..n {
        for j in (i + 1)..n {
            let (axi, ayi, axi2, ayi2) = bbs[i];
            let (axj, ayj, axj2, ayj2) = bbs[j];
            if axi2 + pad < axj
                || axj2 + pad < axi
                || ayi2 + pad < ayj
                || ayj2 + pad < ayi
            {
                continue;
            }
            if should_merge_parallel(&paths[i], &paths[j], merge_radius, min_heading_cos, min_coverage)
            {
                uf_union(&mut parent, &mut rank, i, j);
            }
        }
    }

    // Group members by root
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        let r = uf_find(&mut parent, i);
        groups[r].push(i);
    }

    let mut out: Vec<CommonPath> = Vec::new();
    for members in groups {
        if members.is_empty() {
            continue;
        }
        if members.len() == 1 {
            out.push(paths[members[0]].clone());
            continue;
        }
        // Keeper = longest (tie-break: more nodes, then higher track_count)
        let keeper_i = *members
            .iter()
            .max_by(|&&a, &&b| {
                paths[a]
                    .length_m()
                    .partial_cmp(&paths[b].length_m())
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| paths[a].nodes.len().cmp(&paths[b].nodes.len()))
                    .then_with(|| paths[a].track_count.cmp(&paths[b].track_count))
            })
            .unwrap();
        let mut keeper = paths[keeper_i].clone();
        for &i in &members {
            if i == keeper_i {
                continue;
            }
            absorb_path_into(&mut keeper, &paths[i], merge_radius, min_heading_cos);
        }
        out.push(keeper);
    }

    out
}

// --------------------------- node-level welding ----------------------------
//
// `merge_parallel_paths` can only fuse two *different* paths, and only when the
// shorter one lies on the longer for most of its length. That leaves two very
// common duplicates untouched:
//
//   1. Out-and-backs. A track that runs a corridor, turns around, and comes
//      back becomes a *single* path whose node list doubles over itself. No
//      pairwise merge can ever fix this, because there is only one path.
//   2. Partial overlap. A 2 km path sharing 300 m with a 12 km road fails the
//      whole-path coverage test, so the shared 300 m stays drawn twice.
//
// Welding works at node granularity instead. Paths are visited busiest-first;
// each node either becomes a "kept" node or is absorbed into an existing kept
// node within `radius` (heading-aware). Nodes of the same path are only allowed
// to weld across a large along-path gap, so neighbours and tight switchbacks
// survive. Surviving runs are re-emitted as fragments, bridged back to the
// keeper they joined so junctions do not develop gaps.
//
// Deciding node by node is not enough on its own. A path drifting alongside a
// road crosses in and out of `radius`, so its nodes alternate weld/keep and every
// surviving blip becomes a two-bridge triangle — a sawtooth of spikes along the
// road. Two things suppress that: once a node welds onto a path, its successors
// get a wider radius for that same path (hysteresis), and short kept runs
// bracketed by welds are folded in afterwards rather than emitted as slivers.

/// Extra reach granted to the path the previous node already welded onto.
const WELD_STICKY: f64 = 1.6;

/// Low-pass passes applied to the sideways pull before it moves any node.
const WELD_SMOOTH_PASSES: usize = 3;

/// A node that survived welding, accumulating everything absorbed into it.
struct WeldNode {
    x: f64,
    y: f64,
    heading: [f64; 2],
    sum_w: f64,
    sum_wx: f64,
    sum_wy: f64,
    /// Path this node originated from, and how far along that path it sat.
    src_path: usize,
    src_s: f64,
}

#[derive(Clone, Copy)]
enum Fate {
    /// This node survived as `kept[i]`.
    Kept(u32),
    /// This node was absorbed into `kept[i]`.
    Welded(u32),
}

/// Collapse duplicate centerline strands at node granularity.
///
/// `radius <= 0` disables welding. `min_self_gap_m` is the along-path distance
/// two nodes of the same path must be apart before one may weld onto the other;
/// pass `0.0` for a sensible default derived from `radius` and node spacing.
/// `min_run` is the shortest surviving stretch, in nodes, that is worth emitting
/// as its own fragment; anything shorter that sits between two welded stretches
/// is folded into the road instead of becoming a spike.
pub fn weld_overlaps(
    paths: Vec<CommonPath>,
    radius: f64,
    min_heading_cos: f64,
    min_self_gap_m: f64,
    min_run: usize,
) -> Vec<CommonPath> {
    if radius <= 0.0 || paths.is_empty() {
        return paths;
    }

    let heads: Vec<Vec<[f64; 2]>> = paths.iter().map(path_headings).collect();
    let arcs: Vec<Vec<f64>> = paths.iter().map(path_arclength).collect();

    // A path may only weld onto itself across a gap several radii long, so
    // consecutive nodes and genuine hairpins are never collapsed.
    let self_gaps: Vec<f64> = paths
        .iter()
        .zip(&arcs)
        .map(|(p, s)| {
            if min_self_gap_m > 0.0 {
                return min_self_gap_m;
            }
            let spacing = if p.nodes.len() > 1 {
                s[p.nodes.len() - 1] / (p.nodes.len() - 1) as f64
            } else {
                radius
            };
            (radius * 3.0).max(spacing * 4.0)
        })
        .collect();

    // Busiest and longest paths first: they become the keepers everything else
    // collapses onto, so the surviving geometry is the well-travelled one.
    let lengths: Vec<f64> = paths.iter().map(|p| p.length_m()).collect();
    let mut order: Vec<usize> = (0..paths.len()).collect();
    order.sort_by(|&a, &b| {
        paths[b]
            .track_count
            .cmp(&paths[a].track_count)
            .then_with(|| {
                lengths[b]
                    .partial_cmp(&lengths[a])
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.cmp(&b))
    });

    // Cell must cover the sticky reach: a 3x3 neighbourhood only guarantees
    // candidates out to one cell width.
    let sticky_r = radius * WELD_STICKY;
    let cell = sticky_r.max(1.0);
    let inv_cell = 1.0 / cell;
    let key = |x: f64, y: f64| ((x * inv_cell).floor() as i32, (y * inv_cell).floor() as i32);

    let mut kept: Vec<WeldNode> = Vec::new();
    let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    let mut fates: Vec<Vec<Fate>> = paths
        .iter()
        .map(|p| vec![Fate::Kept(0); p.nodes.len()])
        .collect();
    // (keeper path, absorbed path) pairs, so track counts transfer once each.
    let mut absorbed_pairs: HashSet<(usize, usize)> = HashSet::new();
    let r2 = radius * radius;
    let sticky_r2 = sticky_r * sticky_r;

    for &p_i in &order {
        // Path this node's predecessor welded onto; it gets the wider radius.
        let mut sticky_path: Option<usize> = None;
        for (n_i, node) in paths[p_i].nodes.iter().enumerate() {
            let heading = heads[p_i].get(n_i).copied().unwrap_or([0.0, 0.0]);
            let s_here = arcs[p_i][n_i];

            let (cx, cy) = key(node.x, node.y);
            let mut best: Option<(u32, f64, bool)> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    let Some(bucket) = grid.get(&(cx + dx, cy + dy)) else {
                        continue;
                    };
                    for &k in bucket {
                        let cand = &kept[k as usize];
                        let d2 = dist2(cand.x, cand.y, node.x, node.y);
                        let is_sticky = sticky_path == Some(cand.src_path);
                        let limit = if is_sticky { sticky_r2 } else { r2 };
                        if d2 > limit {
                            continue;
                        }
                        // Prefer the sticky path even if something else is nearer,
                        // so a stretch stays fused to one road instead of flipping.
                        let better = match best {
                            None => true,
                            Some((_, bd, b_sticky)) => match (is_sticky, b_sticky) {
                                (true, false) => true,
                                (false, true) => false,
                                _ => d2 < bd,
                            },
                        };
                        if !better {
                            continue;
                        }
                        if !heading_compatible(heading, cand.heading, min_heading_cos) {
                            continue;
                        }
                        // Same path: require a long detour between the two nodes.
                        if cand.src_path == p_i
                            && (s_here - cand.src_s).abs() < self_gaps[p_i]
                        {
                            continue;
                        }
                        best = Some((k, d2, is_sticky));
                    }
                }
            }

            match best {
                Some((k, _, _)) => {
                    let target = &mut kept[k as usize];
                    target.sum_w += node.weight;
                    target.sum_wx += node.x * node.weight;
                    target.sum_wy += node.y * node.weight;
                    let keeper_path = target.src_path;
                    fates[p_i][n_i] = Fate::Welded(k);
                    sticky_path = Some(keeper_path);
                    if keeper_path != p_i {
                        absorbed_pairs.insert((keeper_path, p_i));
                    }
                }
                None => {
                    let idx = kept.len() as u32;
                    kept.push(WeldNode {
                        x: node.x,
                        y: node.y,
                        heading,
                        sum_w: node.weight,
                        sum_wx: node.x * node.weight,
                        sum_wy: node.y * node.weight,
                        src_path: p_i,
                        src_s: s_here,
                    });
                    grid.entry((cx, cy)).or_default().push(idx);
                    fates[p_i][n_i] = Fate::Kept(idx);
                    sticky_path = None;
                }
            }
        }
    }

    // Fold away kept runs too short to be worth their own fragment. Left alone
    // they emit a bridge on each side and read as a spike off the road.
    let mut redirect: Vec<usize> = (0..kept.len()).collect();
    if min_run > 1 {
        for fate in &mut fates {
            let len = fate.len();
            let mut i = 0;
            while i < len {
                if matches!(fate[i], Fate::Welded(_)) {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while j < len && matches!(fate[j], Fate::Kept(_)) {
                    j += 1;
                }
                let before = (i > 0).then(|| fate[i - 1]);
                let after = (j < len).then(|| fate[j]);
                // Only blips *attached* to welded stretches; a whole path that
                // simply stayed unwelded must survive untouched.
                let anchor = match (before, after) {
                    (Some(Fate::Welded(k)), _) | (_, Some(Fate::Welded(k))) => Some(k),
                    _ => None,
                };
                if let (Some(anchor), true) = (anchor, j - i < min_run) {
                    let target = uf_find(&mut redirect, anchor as usize);
                    for slot in &mut fate[i..j] {
                        if let Fate::Kept(k) = *slot {
                            let src = uf_find(&mut redirect, k as usize);
                            if src != target {
                                let (w, wx, wy) = {
                                    let n = &kept[src];
                                    (n.sum_w, n.sum_wx, n.sum_wy)
                                };
                                let t = &mut kept[target];
                                t.sum_w += w;
                                t.sum_wx += wx;
                                t.sum_wy += wy;
                                // Emptied out; its mass now lives in `target`.
                                kept[src].sum_w = 0.0;
                                redirect[src] = target;
                            }
                            *slot = Fate::Welded(target as u32);
                        }
                    }
                }
                i = j;
            }
        }
    }

    // Keeper positions only settle once every contribution is in. Deferring the
    // average keeps the grid valid during the pass above (nodes never move).
    //
    // Only the component across the path is applied. A tangential shift just
    // shuffles nodes along their own centerline, and neighbours sliding past each
    // other is what puts kinks in an otherwise straight road.
    let mut shift: Vec<[f64; 2]> = vec![[0.0, 0.0]; kept.len()];
    for (i, k) in kept.iter().enumerate() {
        if k.sum_w <= 0.0 {
            continue;
        }
        let mut dx = k.sum_wx / k.sum_w - k.x;
        let mut dy = k.sum_wy / k.sum_w - k.y;
        let hn = (k.heading[0] * k.heading[0] + k.heading[1] * k.heading[1]).sqrt();
        if hn >= 1e-9 {
            let (hx, hy) = (k.heading[0] / hn, k.heading[1] / hn);
            let along = dx * hx + dy * hy;
            dx -= along * hx;
            dy -= along * hy;
        }
        // Never let a node travel further than the weld radius. Folding in a long
        // stretch can otherwise pull one node far off the road as a spike.
        let d = (dx * dx + dy * dy).sqrt();
        if d > radius {
            let s = radius / d;
            dx *= s;
            dy *= s;
        }
        shift[i] = [dx, dy];
    }

    // Absorbed nodes land on whichever keeper is nearest, so along a pair of
    // parallel strands some keepers get pulled toward the other strand and their
    // neighbours get nothing. Applied raw that alternation is a sawtooth with the
    // amplitude of the gap between the strands, so the pull is low-passed along
    // each surviving run before it is applied.
    for fate in &fates {
        let mut i = 0;
        while i < fate.len() {
            let Fate::Kept(_) = fate[i] else {
                i += 1;
                continue;
            };
            let mut j = i;
            while j < fate.len() && matches!(fate[j], Fate::Kept(_)) {
                j += 1;
            }
            let run: Vec<usize> = fate[i..j]
                .iter()
                .filter_map(|f| match f {
                    Fate::Kept(k) => Some(*k as usize),
                    Fate::Welded(_) => None,
                })
                .collect();
            for _ in 0..WELD_SMOOTH_PASSES {
                let before: Vec<[f64; 2]> = run.iter().map(|&k| shift[k]).collect();
                for (n, &k) in run.iter().enumerate() {
                    let prev = before[n.saturating_sub(1)];
                    let next = before[(n + 1).min(before.len() - 1)];
                    let cur = before[n];
                    shift[k] = [
                        0.25 * prev[0] + 0.5 * cur[0] + 0.25 * next[0],
                        0.25 * prev[1] + 0.5 * cur[1] + 0.25 * next[1],
                    ];
                }
            }
            i = j;
        }
    }

    for (k, s) in kept.iter_mut().zip(&shift) {
        k.x += s[0];
        k.y += s[1];
    }

    let resolved: Vec<usize> = (0..kept.len())
        .map(|i| uf_find(&mut redirect, i))
        .collect();

    let mut extra_tracks = vec![0u32; paths.len()];
    for &(keeper, absorbed) in &absorbed_pairs {
        extra_tracks[keeper] = extra_tracks[keeper].saturating_add(paths[absorbed].track_count);
    }

    let mut out: Vec<CommonPath> = Vec::new();
    for p_i in 0..paths.len() {
        let fate = &fates[p_i];
        let track_count = paths[p_i].track_count.saturating_add(extra_tracks[p_i]);
        let mut i = 0;
        while i < fate.len() {
            let Fate::Kept(_) = fate[i] else {
                i += 1;
                continue;
            };
            let mut j = i;
            while j < fate.len() && matches!(fate[j], Fate::Kept(_)) {
                j += 1;
            }

            let mut nodes: Vec<PathNode> = Vec::with_capacity(j - i + 2);
            // Bridge back to whatever the preceding node welded onto, so a
            // fragment still connects to the road it branched off.
            if i > 0 {
                if let Fate::Welded(k) = fate[i - 1] {
                    let anchor = &kept[resolved[k as usize]];
                    if let Fate::Kept(first) = fate[i] {
                        nodes.push(PathNode {
                            x: anchor.x,
                            y: anchor.y,
                            weight: kept[resolved[first as usize]].sum_w,
                        });
                    }
                }
            }
            for f in &fate[i..j] {
                if let Fate::Kept(k) = f {
                    let n = &kept[resolved[*k as usize]];
                    nodes.push(PathNode {
                        x: n.x,
                        y: n.y,
                        weight: n.sum_w,
                    });
                }
            }
            if j < fate.len() {
                if let Fate::Welded(k) = fate[j] {
                    let anchor = &kept[resolved[k as usize]];
                    let weight = nodes.last().map(|n| n.weight).unwrap_or(1.0);
                    nodes.push(PathNode {
                        x: anchor.x,
                        y: anchor.y,
                        weight,
                    });
                }
            }

            if nodes.len() >= 2 {
                out.push(CommonPath { nodes, track_count });
            }
            i = j;
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uneven_samples_on_a_bend_count_once_per_pass() {
        let road = vec![
            [0., 0.], [10., 0.], [20., 0.], [30., 0.],
            [30., 10.], [30., 20.], [30., 30.],
        ];
        // The second activity skips a node and bunches up at the corner.
        let bend = vec![
            [0., 0.], [20., 0.], [29., 0.], [30., 0.],
            [30., 1.], [30., 20.], [30., 30.],
        ];
        let mut paths = vec![CommonPath::from_points(&road)];
        count_passes(&mut paths, &[road, bend], 12., 0.5);
        assert!(paths[0].nodes.iter().all(|n| n.weight == 2.0));
    }

    #[test]
    fn partial_return_adds_one_pass_only_where_traveled() {
        let road: Vec<_> = (0..=30).map(|i| [i as f64 * 10., 0.]).collect();
        let mut full = road.clone();
        full.extend(road.iter().rev().skip(1).copied());
        let mut partial = road.clone();
        partial.extend(road[15..].iter().rev().skip(1).copied());
        let tracks = vec![full, partial];
        let joined = join_common_paths(&tracks, 15., 0.5, 3);
        let mut paths = weld_overlaps(joined, 15., 0.5, 0., 3);
        count_passes(&mut paths, &tracks, 15., 0.5);
        let nodes = &paths[0].nodes;
        assert!(nodes.len() >= 26);
        assert!(nodes[0..15].iter().all(|n| n.weight == 3.0));
        assert!(nodes[15..26].iter().all(|n| n.weight == 4.0));
    }

    #[test]
    fn nearby_roads_do_not_share_visits_or_fill_a_hairpin() {
        let hairpin = vec![[0., 0.], [100., 0.], [100., 10.], [0., 10.]];
        let road = vec![[0., -5.], [100., -5.]];
        let mut paths = vec![CommonPath::from_points(&hairpin), CommonPath::from_points(&road)];
        let shortcut = vec![[0., 0.], [0., 10.]];
        count_passes(&mut paths, &[hairpin, road, shortcut], 15., 0.);
        let weights: Vec<_> = paths[0].nodes.iter().map(|n| n.weight).collect();
        assert_eq!(weights, vec![2., 1., 1., 2.]);
        assert!(paths[1].nodes.iter().all(|n| n.weight == 1.));
    }

    #[test]
    fn joins_parallel_noisy_corridors() {
        let mut tracks = Vec::new();
        for k in 0..3 {
            let mut t = Vec::new();
            for i in 0..20 {
                let y = i as f64 * 5.0;
                let x = 50.0 + (k as f64 - 1.0) * 0.8;
                t.push([x, y]);
            }
            tracks.push(t);
        }
        // branch off the third track
        let mut branch = tracks[2][..10].to_vec();
        for i in 0..15 {
            branch.push([50.0 + i as f64 * 5.0, 50.0]);
        }
        tracks[2] = branch;

        let paths = join_common_paths(&tracks, 8.0, 0.5, 2);
        let paths = filter_paths(paths, 1, 20.0, 1.0);
        assert!(paths.len() >= 2);
        let main = paths.iter().max_by_key(|p| p.track_count).unwrap();
        assert!(main.track_count >= 2);
        let mean_x: f64 =
            main.nodes.iter().map(|n| n.x).sum::<f64>() / main.nodes.len() as f64;
        assert!((mean_x - 50.0).abs() < 2.0);
    }

    #[test]
    fn merges_parallel_centerlines() {
        // Two parallel corridors ~8m apart that join never fused.
        let mut a = CommonPath::from_points(
            &(0..40)
                .map(|i| [0.0, i as f64 * 10.0])
                .collect::<Vec<_>>(),
        );
        a.track_count = 5;
        let mut b = CommonPath::from_points(
            &(0..40)
                .map(|i| [8.0, i as f64 * 10.0 + 1.0])
                .collect::<Vec<_>>(),
        );
        b.track_count = 3;
        // Unrelated path far away
        let c = CommonPath::from_points(
            &(0..10)
                .map(|i| [500.0, i as f64 * 10.0])
                .collect::<Vec<_>>(),
        );

        let merged = merge_parallel_paths(vec![a, b, c], 15.0, 0.5, 0.5);
        assert_eq!(merged.len(), 2);
        let main = merged.iter().max_by_key(|p| p.track_count).unwrap();
        assert_eq!(main.track_count, 8);
        let mean_x: f64 =
            main.nodes.iter().map(|n| n.x).sum::<f64>() / main.nodes.len() as f64;
        assert!(mean_x > 0.0 && mean_x < 8.0);
    }

    /// Fraction of nodes sitting within `r` of a non-adjacent node of the same path.
    fn self_overlap(path: &CommonPath, r: f64, min_gap: usize) -> f64 {
        let n = path.nodes.len();
        if n < 3 {
            return 0.0;
        }
        let mut hit = 0;
        for i in 0..n {
            let folded = (0..n).any(|j| {
                (j as isize - i as isize).unsigned_abs() > min_gap
                    && dist2(
                        path.nodes[i].x,
                        path.nodes[i].y,
                        path.nodes[j].x,
                        path.nodes[j].y,
                    ) <= r * r
            });
            if folded {
                hit += 1;
            }
        }
        hit as f64 / n as f64
    }

    /// An out-and-back is a *single* path folded over itself, so no pairwise
    /// merge can fix it — only welding can.
    #[test]
    fn welds_out_and_back_onto_itself() {
        let mut pts: Vec<[f64; 2]> = (0..40).map(|i| [0.0, i as f64 * 10.0]).collect();
        // return leg, offset by GPS-scale noise
        pts.extend((0..40).rev().map(|i| [6.0, i as f64 * 10.0 + 2.0]));
        let folded = CommonPath::from_points(&pts);
        assert!(self_overlap(&folded, 15.0, 4) > 0.9);

        // The existing pairwise merge cannot touch it.
        let untouched = merge_parallel_paths(vec![folded.clone()], 15.0, 0.5, 0.5);
        assert!(self_overlap(&untouched[0], 15.0, 4) > 0.9);

        let welded = weld_overlaps(vec![folded], 15.0, 0.5, 0.0, 3);
        let total: usize = welded.iter().map(|p| p.nodes.len()).sum();
        assert!(total < 50, "return leg should collapse, got {total} nodes");
        for p in &welded {
            assert!(self_overlap(p, 15.0, 4) < 0.1);
        }
        // Both legs land in the averaged corridor between x=0 and x=6.
        let main = welded.iter().max_by_key(|p| p.nodes.len()).unwrap();
        let mean_x: f64 = main.nodes.iter().map(|n| n.x).sum::<f64>() / main.nodes.len() as f64;
        assert!(mean_x > 0.5 && mean_x < 5.5, "mean_x = {mean_x}");
        // Weight doubles where the two legs fused.
        assert!(main.nodes.iter().any(|n| n.weight > 1.5));
    }

    /// Partial overlap: only the shared stretch should collapse, and the spur
    /// that continues past it must survive.
    #[test]
    fn welds_only_the_shared_stretch() {
        let mut road = CommonPath::from_points(
            &(0..60).map(|i| [0.0, i as f64 * 10.0]).collect::<Vec<_>>(),
        );
        road.track_count = 20;
        // Runs alongside the road for 100 m, then peels away east.
        let mut spur_pts: Vec<[f64; 2]> = (0..10).map(|i| [5.0, i as f64 * 10.0]).collect();
        spur_pts.extend((1..30).map(|i| [5.0 + i as f64 * 10.0, 100.0]));
        let spur = CommonPath::from_points(&spur_pts);

        let welded = weld_overlaps(vec![road, spur], 15.0, 0.5, 0.0, 3);
        // The road survives whole; the spur keeps only its eastward leg.
        let longest = welded
            .iter()
            .max_by(|a, b| a.length_m().partial_cmp(&b.length_m()).unwrap())
            .unwrap();
        assert!(longest.nodes.len() >= 60);
        let eastward: Vec<&CommonPath> = welded
            .iter()
            .filter(|p| p.nodes.iter().any(|n| n.x > 100.0))
            .collect();
        assert_eq!(eastward.len(), 1);
        // The spur fragment is bridged back to the road it left.
        assert!(eastward[0].nodes.first().is_some_and(|n| n.x < 20.0));
    }

    /// A tight switchback is a real feature, not a duplicate: the along-path gap
    /// guard must keep it.
    #[test]
    fn keeps_tight_switchback() {
        let mut pts: Vec<[f64; 2]> = (0..10).map(|i| [0.0, i as f64 * 10.0]).collect();
        pts.extend((0..10).rev().map(|i| [12.0, i as f64 * 10.0]));
        let path = CommonPath::from_points(&pts);
        // Gap guard of 3 x radius = 300 m exceeds the 190 m of this hairpin.
        let welded = weld_overlaps(vec![path], 100.0, 0.5, 0.0, 3);
        let total: usize = welded.iter().map(|p| p.nodes.len()).sum();
        assert_eq!(total, 20);
    }

    /// A distant unmatched scrap must not drag a road node out to meet it. With
    /// a large `min_stretch` the scrap is force-folded into the nearest path, and
    /// an unbounded absorb turns that into a long spike.
    #[test]
    fn distant_scrap_does_not_spike_the_road() {
        // A straight north-south road, driven twice so it becomes a real path.
        let road: Vec<[f64; 2]> = (0..60).map(|i| [0.0, i as f64 * 15.0]).collect();
        // A second track that follows the road, then jumps 400 m east for a few
        // samples — too short to earn its own path when min_stretch is large.
        let mut wanderer: Vec<[f64; 2]> = (0..40).map(|i| [1.0, i as f64 * 15.0]).collect();
        wanderer.extend((0..4).map(|i| [400.0, 600.0 + i as f64 * 15.0]));

        let paths = join_common_paths(&[road.clone(), road, wanderer], 20.0, 0.5, 20);
        let max_x = paths
            .iter()
            .flat_map(|p| p.nodes.iter())
            .map(|n| n.x)
            .fold(0.0, f64::max);
        assert!(
            max_x < 100.0,
            "a node was dragged {max_x:.0} m east toward a distant scrap"
        );
    }

    /// Welding must never move a node further than the weld radius, however much
    /// mass gets folded into it.
    #[test]
    fn welding_never_drags_a_node_far() {
        let road = CommonPath::from_points(
            &(0..60).map(|i| [0.0, i as f64 * 15.0]).collect::<Vec<_>>(),
        );
        // A path that touches the road, wanders well off it, and comes back.
        let mut wander: Vec<[f64; 2]> = vec![[5.0, 0.0], [5.0, 15.0]];
        wander.extend((1..6).map(|i| [i as f64 * 40.0, 30.0]));
        wander.push([5.0, 45.0]);
        let strand = CommonPath::from_points(&wander);

        let welded = weld_overlaps(vec![road, strand], 25.0, 0.5, 0.0, 20);
        for p in &welded {
            for n in &p.nodes {
                assert!(
                    n.x <= 200.0 + 25.0,
                    "node pulled to x={:.0}, beyond its own geometry",
                    n.x
                );
            }
        }
        // The road itself must stay straight: no node more than the radius off.
        let straight = welded
            .iter()
            .max_by_key(|p| p.nodes.len())
            .unwrap();
        for n in &straight.nodes {
            assert!(n.x.abs() <= 25.0, "road node bent out to x={:.0}", n.x);
        }
    }

    #[test]
    fn weld_is_disabled_at_zero_radius() {
        let path = CommonPath::from_points(&[[0.0, 0.0], [0.0, 10.0], [0.0, 20.0]]);
        let out = weld_overlaps(vec![path], 0.0, 0.5, 0.0, 3);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].nodes.len(), 3);
    }
}
