//! End-to-end export → PNG pipeline used by the WASM UI.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read};

use flate2::read::GzDecoder;
use serde::Deserialize;
use zip::ZipArchive;

use crate::background::Background;
use crate::crop::{apply_crop, visible_miles, Crop};
use crate::geo::{
    bounds_from_points, filter_tracks_to_bounds, latlon_to_xy, named_region, origin_from_tracks,
    resample_track, xy_to_latlon, Bounds,
};
use crate::heatmap::render_density;
use crate::parse_fit;
use crate::parse_gpx;
use crate::parse_samsung;
use crate::path_joining;
use crate::raster::rasterize_paths;
use crate::tiff::encode_tiff_raw;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenderOptions {
    pub algorithm: Algorithm,
    pub region: RegionSpec,
    #[serde(default = "default_background")]
    pub background: String,
    #[serde(default = "default_gradient")]
    pub gradient: crate::gradient::GradientSpec,
    #[serde(default = "default_size")]
    pub width: u32,
    #[serde(default = "default_size")]
    pub height: u32,
    #[serde(default = "default_true")]
    pub include_fit: bool,
    #[serde(default = "default_true")]
    pub include_gpx: bool,
    #[serde(default)]
    pub excluded_activities: Vec<String>,
    #[serde(default)]
    pub excluded_zips: Vec<String>,
    // heatmap
    #[serde(default = "default_sigma")]
    pub sigma: f64,
    #[serde(default = "default_intensity")]
    pub intensity_scale: f64,
    // common paths
    #[serde(default = "default_min_tracks")]
    pub min_tracks: u32,
    #[serde(default = "default_match_radius")]
    pub match_radius: f64,
    #[serde(default = "default_merge_radius")]
    pub merge_radius: f64,
    #[serde(default = "default_min_merge_coverage")]
    pub min_merge_coverage: f64,
    /// Along-path distance before a path may weld onto itself. 0 = auto.
    #[serde(default)]
    pub weld_self_gap_m: f64,
    #[serde(default = "default_spacing")]
    pub sample_spacing_m: f64,
    #[serde(default = "default_heading_cos")]
    pub min_heading_cos: f64,
    #[serde(default = "default_stretch")]
    pub min_stretch: usize,
    #[serde(default = "default_min_length")]
    pub min_length_m: f64,
    #[serde(default = "default_mean_weight")]
    pub min_mean_weight: f64,
    #[serde(default = "default_min_line_width")]
    pub min_line_width: f64,
    #[serde(default = "default_max_line_width")]
    pub max_line_width: f64,
    #[serde(default)]
    pub max_width_at: f64,
    /// Soft stroke edges for common-path rasters. Default on.
    #[serde(default = "default_true")]
    pub antialias: bool,
    #[serde(default)]
    pub crop: Crop,
    #[serde(default)]
    pub output: Output,
}

/// Browser layers are uncropped PNGs. The browser adds artwork before exporting.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Output {
    #[default]
    Print,
    SolidLayer,
    TransparentLayer,
}

fn default_background() -> String {
    "black".into()
}
fn default_gradient() -> crate::gradient::GradientSpec {
    crate::gradient::GradientSpec::Name("temp".into())
}
fn default_size() -> u32 {
    2048
}
fn default_true() -> bool {
    true
}
fn default_sigma() -> f64 {
    1.0
}
fn default_intensity() -> f64 {
    10.0
}
fn default_min_tracks() -> u32 {
    2
}
fn default_match_radius() -> f64 {
    25.0
}
fn default_merge_radius() -> f64 {
    25.0
}
fn default_min_merge_coverage() -> f64 {
    0.5
}
fn default_spacing() -> f64 {
    15.0
}
fn default_heading_cos() -> f64 {
    0.5
}
fn default_stretch() -> usize {
    3
}
fn default_min_length() -> f64 {
    50.0
}
fn default_mean_weight() -> f64 {
    1.0
}
fn default_min_line_width() -> f64 {
    1.0
}
fn default_max_line_width() -> f64 {
    4.0
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Algorithm {
    Heatmap,
    CommonPaths,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RegionSpec {
    Named {
        name: String,
    },
    #[serde(rename_all = "camelCase")]
    Custom {
        ul_lat: f64,
        ul_lon: f64,
        miles: f64,
    },
    #[serde(rename_all = "camelCase")]
    Auto {
        #[serde(default = "default_pad")]
        padding_frac: f64,
    },
    #[serde(rename_all = "camelCase")]
    View {
        ul_lat: f64,
        ul_lon: f64,
        br_lat: f64,
        br_lon: f64,
    },
}

fn default_pad() -> f64 {
    0.08
}

#[derive(Clone, Debug)]
pub struct Track {
    pub points: Vec<[f64; 2]>,
    pub activity: String,
    pub from_fit: bool,
    pub source: String,
}

#[derive(Clone, Debug)]
pub struct Dataset {
    pub tracks: Vec<Track>,
    pub file_count: u32,
    pub path_cache: Option<PathCache>,
}

#[derive(Clone, Debug)]
pub struct PathCache {
    key: PathCacheKey,
    bounds: Bounds,
    polylines: Vec<Vec<[f64; 2]>>,
    weights: Vec<Vec<f64>>,
    counts: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
struct PathCacheKey {
    include_fit: bool,
    include_gpx: bool,
    excluded_activities: Vec<String>,
    excluded_zips: Vec<String>,
    min_tracks: u32,
    match_radius: f64,
    merge_radius: f64,
    min_merge_coverage: f64,
    weld_self_gap_m: f64,
    sample_spacing_m: f64,
    min_heading_cos: f64,
    min_stretch: usize,
    min_length_m: f64,
    min_mean_weight: f64,
}

fn path_cache_key(opts: &RenderOptions) -> PathCacheKey {
    PathCacheKey {
        include_fit: opts.include_fit,
        include_gpx: opts.include_gpx,
        excluded_activities: opts.excluded_activities.clone(),
        excluded_zips: opts.excluded_zips.clone(),
        min_tracks: opts.min_tracks,
        match_radius: opts.match_radius,
        merge_radius: opts.merge_radius,
        min_merge_coverage: opts.min_merge_coverage,
        weld_self_gap_m: opts.weld_self_gap_m,
        sample_spacing_m: opts.sample_spacing_m,
        min_heading_cos: opts.min_heading_cos,
        min_stretch: opts.min_stretch,
        min_length_m: opts.min_length_m,
        min_mean_weight: opts.min_mean_weight,
    }
}

#[derive(Clone, Debug)]
pub struct LoadStats {
    pub activity_counts: BTreeMap<String, u32>,
    pub zip_counts: BTreeMap<String, u32>,
    pub file_count: u32,
    pub track_count: u32,
    pub point_count: u32,
    pub lat_min: f64,
    pub lat_max: f64,
    pub lon_min: f64,
    pub lon_max: f64,
}

#[derive(Clone, Debug)]
pub struct RenderResult {
    pub miles: f64,
    pub png: Vec<u8>,
    pub tiff: Vec<u8>,
    pub message: String,
    pub path_count: u32,
    pub point_count: u32,
    pub max_visits: f64,
    pub bounds: Bounds,
}

fn gunzip(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(data);
    let mut out = Vec::new();
    decoder
        .read_to_end(&mut out)
        .map_err(|e| format!("gzip: {e}"))?;
    Ok(out)
}

fn is_activity_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.contains("__macosx") || lower.ends_with(".ds_store") {
        return false;
    }
    lower.ends_with(".fit")
        || lower.ends_with(".fit.gz")
        || lower.ends_with(".gpx")
        || parse_samsung::is_location_json_name(name)
}

fn unzipped_fit_name(gz_name: &str) -> String {
    let lower = gz_name.to_ascii_lowercase();
    if let Some(stripped) = lower.strip_suffix(".gz") {
        let end = gz_name.len() - (lower.len() - stripped.len());
        gz_name[..end].to_string()
    } else {
        gz_name.to_string()
    }
}

fn read_activities(reader: impl Read, prefix: &str, activities: &mut HashMap<String, String>) {
    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(reader);
    let Ok(headers) = csv.headers() else { return };
    let column = |key| headers.iter().position(|h| h.trim() == key);
    let (Some(file), Some(kind)) = (column("Filename"), column("Activity Type")) else {
        return;
    };
    for row in csv.records().flatten() {
        if let (Some(path), Some(activity)) = (row.get(file), row.get(kind)) {
            if !path.trim().is_empty() && !activity.trim().is_empty() {
                let name = format!("{prefix}{}", path.trim().trim_start_matches("./"));
                activities.insert(unzipped_fit_name(&name), activity.trim().to_owned());
            }
        }
    }
}

fn gpx_activity(sport: &str) -> &str {
    match sport.to_ascii_lowercase().as_str() {
        "run" | "running" => "Run",
        "hike" | "hiking" => "Hike",
        "walking" | "walk" => "Walk",
        "cycling" | "biking" | "ride" => "Ride",
        "swimming" | "swim" => "Swim",
        "alpineski" => "Alpine Ski",
        "" => "Unknown",
        _ => sport,
    }
}

fn fit_activity(sport: u8) -> &'static str {
    match sport {
        1 => "Run",
        2 | 21 => "Ride",
        4 => "Elliptical",
        5 => "Swim",
        11 => "Walk",
        13 => "Alpine Ski",
        17 => "Hike",
        _ => "Unknown",
    }
}

fn is_nested_zip_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".zip") && !lower.contains("__macosx")
}

fn haversine_m(a: [f64; 2], b: [f64; 2]) -> f64 {
    let r = 6_371_000.0;
    let lat1 = a[0].to_radians();
    let lat2 = b[0].to_radians();
    let dlat = (b[0] - a[0]).to_radians();
    let dlon = (b[1] - a[1]).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

fn track_length_m(points: &[[f64; 2]]) -> f64 {
    points.windows(2).map(|w| haversine_m(w[0], w[1])).sum()
}

fn quantize_coord(v: f64) -> i32 {
    (v * 2_000.0).round() as i32
}

fn track_fingerprint(track: &Track) -> (i32, i32, i32, i32, i32, i32, i32) {
    let start = track.points[0];
    let end = *track.points.last().unwrap();
    let mid = track.points[track.points.len() / 2];
    let length_bucket = (track_length_m(&track.points) / 40.0).round() as i32;
    (
        quantize_coord(start[0]),
        quantize_coord(start[1]),
        quantize_coord(mid[0]),
        quantize_coord(mid[1]),
        quantize_coord(end[0]),
        quantize_coord(end[1]),
        length_bucket,
    )
}

fn activity_for_fit(data: &[u8], csv_activity: Option<&String>) -> String {
    if let Some(activity) = csv_activity {
        return activity.clone();
    }
    parse_fit::parse_fit_sport(data)
        .map(fit_activity)
        .unwrap_or("Unknown")
        .to_string()
}

fn ingest_activity_file(
    name: &str,
    data: Vec<u8>,
    activities: &HashMap<String, String>,
    source: &str,
    tracks: &mut Vec<Track>,
    file_count: &mut u32,
) -> Result<(), String> {
    let lower = name.to_ascii_lowercase();
    let is_fit_gz = lower.ends_with(".fit.gz");
    let is_fit = lower.ends_with(".fit") && !is_fit_gz;
    let is_gpx = lower.ends_with(".gpx");
    let data = if is_fit_gz { gunzip(&data)? } else { data };
    let csv_activity = activities.get(&unzipped_fit_name(name));
    if is_fit || is_fit_gz {
        let coords = parse_fit::parse_fit_coords(&data);
        if coords.len() >= 2 {
            tracks.push(Track {
                points: coords,
                activity: activity_for_fit(&data, csv_activity),
                from_fit: true,
                source: source.to_string(),
            });
            *file_count += 1;
        }
    } else if is_gpx {
        let gpx_tracks = parse_gpx::parse_gpx_bytes(&data);
        if !gpx_tracks.is_empty() {
            *file_count += 1;
            tracks.extend(gpx_tracks.into_iter().map(|track| {
                Track {
                    activity: csv_activity
                        .cloned()
                        .unwrap_or_else(|| gpx_activity(&track.sport).into()),
                    points: track.points,
                    from_fit: false,
                    source: source.to_string(),
                }
            }));
        }
    } else if parse_samsung::is_location_json_name(name) {
        let points = parse_samsung::parse_location_json(&data);
        if points.len() >= 2 {
            let activity = parse_samsung::exercise_uuid_from_name(name)
                .and_then(|uuid| activities.get(uuid).cloned())
                .or_else(|| {
                    name.rsplit('/')
                        .next()
                        .and_then(|base| activities.get(base).cloned())
                })
                .unwrap_or_else(|| "Unknown".into());
            tracks.push(Track {
                points,
                activity,
                from_fit: false,
                source: source.to_string(),
            });
            *file_count += 1;
        }
    }
    Ok(())
}

fn load_tracks_from_zip_inner(
    zip_bytes: &[u8],
    source: &str,
    depth: u8,
    progress: &mut impl FnMut(&str),
    tracks: &mut Vec<Track>,
    file_count: &mut u32,
) -> Result<(), String> {
    if depth > 3 {
        return Ok(());
    }
    let mut archive =
        ZipArchive::new(Cursor::new(zip_bytes)).map_err(|e| format!("Invalid zip: {e}"))?;

    let mut activities = HashMap::new();
    let mut names = Vec::with_capacity(archive.len());
    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().to_string();
        if name.rsplit('/').next() == Some("activities.csv") {
            read_activities(
                file,
                name.strip_suffix("activities.csv").unwrap(),
                &mut activities,
            );
        } else if parse_samsung::is_exercise_csv_name(&name) {
            parse_samsung::read_exercise_csv(file, &mut activities);
        }
        names.push(name);
    }

    let mut uncompressed_fit = HashSet::new();
    for name in &names {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".fit") && !lower.ends_with(".fit.gz") {
            uncompressed_fit.insert(name.clone());
        }
    }

    for i in 0..archive.len() {
        if i % 25 == 0 {
            progress(&format!("Reading {source}… {}/{}", i, names.len()));
        }
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().to_string();
        if file.is_dir() {
            continue;
        }
        if is_nested_zip_name(&name) {
            let mut data = Vec::new();
            file.read_to_end(&mut data).map_err(|e| e.to_string())?;
            drop(file);
            load_tracks_from_zip_inner(&data, source, depth + 1, progress, tracks, file_count)?;
            continue;
        }
        if !is_activity_name(&name) {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".fit.gz") && uncompressed_fit.contains(&unzipped_fit_name(&name)) {
            continue;
        }

        let mut data = Vec::new();
        file.read_to_end(&mut data).map_err(|e| e.to_string())?;
        drop(file);
        ingest_activity_file(&name, data, &activities, source, tracks, file_count)?;
    }
    Ok(())
}

/// Pull ordered GPS tracks out of a Strava/Garmin/Samsung Health zip.
pub fn load_tracks_from_zip(
    zip_bytes: &[u8],
    progress: impl FnMut(&str),
) -> Result<Dataset, String> {
    load_tracks_from_named_zip(zip_bytes, "export.zip", progress)
}

pub fn load_tracks_from_named_zip(
    zip_bytes: &[u8],
    source: &str,
    mut progress: impl FnMut(&str),
) -> Result<Dataset, String> {
    progress("Opening zip…");
    let mut tracks = Vec::new();
    let mut file_count = 0u32;
    load_tracks_from_zip_inner(zip_bytes, source, 0, &mut progress, &mut tracks, &mut file_count)?;
    if tracks.is_empty() {
        return Err("No GPS tracks found. Upload a Strava, Garmin, or Samsung Health export zip.".into());
    }
    progress(&format!(
        "Loaded {file_count} files · {} tracks",
        tracks.len()
    ));
    Ok(Dataset {
        tracks,
        file_count,
        path_cache: None,
    })
}

pub fn load_tracks_from_zips(
    zips: &[(String, Vec<u8>)],
    mut progress: impl FnMut(&str),
) -> Result<Dataset, String> {
    if zips.is_empty() {
        return Err("Choose at least one export zip.".into());
    }
    let mut tracks = Vec::new();
    let mut file_count = 0u32;
    let mut errors = Vec::new();
    for (name, bytes) in zips {
        progress(&format!("Opening {name}…"));
        if let Err(err) = load_tracks_from_zip_inner(
            bytes,
            name,
            0,
            &mut progress,
            &mut tracks,
            &mut file_count,
        ) {
            errors.push(format!("{name}: {err}"));
        }
    }
    if tracks.is_empty() {
        return Err(if errors.is_empty() {
            "No GPS tracks found. Upload a Strava, Garmin, or Samsung Health export zip.".into()
        } else {
            errors.join(" ")
        });
    }
    progress(&format!(
        "Loaded {file_count} files · {} tracks from {} zip{}",
        tracks.len(),
        zips.len(),
        if zips.len() == 1 { "" } else { "s" }
    ));
    Ok(Dataset {
        tracks,
        file_count,
        path_cache: None,
    })
}

fn track_in_zips(track: &Track, excluded_zips: &[String]) -> bool {
    !excluded_zips.iter().any(|name| name == &track.source)
}

fn deduped_tracks<'a>(
    ds: &'a Dataset,
    excluded_zips: &[String],
    include_fit: bool,
    include_gpx: bool,
    excluded_activities: &[String],
) -> Vec<&'a Track> {
    let mut seen: HashMap<(i32, i32, i32, i32, i32, i32, i32), String> = HashMap::new();
    let mut out = Vec::new();
    for track in &ds.tracks {
        if track.from_fit {
            if !include_fit {
                continue;
            }
        } else if !include_gpx {
            continue;
        }
        if excluded_activities.iter().any(|name| name == &track.activity) {
            continue;
        }
        if !track_in_zips(track, excluded_zips) {
            continue;
        }
        if track.points.len() < 2 {
            continue;
        }
        let fingerprint = track_fingerprint(track);
        match seen.get(&fingerprint) {
            Some(source) if source != &track.source => continue,
            Some(_) => out.push(track),
            None => {
                seen.insert(fingerprint, track.source.clone());
                out.push(track);
            }
        }
    }
    out
}

pub fn dataset_stats(ds: &Dataset) -> LoadStats {
    dataset_stats_with_zips(ds, &[])
}

pub fn dataset_stats_with_zips(ds: &Dataset, excluded_zips: &[String]) -> LoadStats {
    let mut zip_counts = BTreeMap::new();
    for track in &ds.tracks {
        *zip_counts.entry(track.source.clone()).or_default() += 1;
    }
    let selected = deduped_tracks(ds, excluded_zips, true, true, &[]);
    let mut point_count = 0u32;
    let mut lat_min = f64::INFINITY;
    let mut lat_max = f64::NEG_INFINITY;
    let mut lon_min = f64::INFINITY;
    let mut lon_max = f64::NEG_INFINITY;
    let mut activity_counts = BTreeMap::new();
    for track in &selected {
        *activity_counts.entry(track.activity.clone()).or_default() += 1;
        for [lat, lon] in &track.points {
            point_count += 1;
            lat_min = lat_min.min(*lat);
            lat_max = lat_max.max(*lat);
            lon_min = lon_min.min(*lon);
            lon_max = lon_max.max(*lon);
        }
    }
    if selected.is_empty() {
        lat_min = 0.0;
        lat_max = 0.0;
        lon_min = 0.0;
        lon_max = 0.0;
    }
    LoadStats {
        activity_counts,
        zip_counts,
        file_count: ds.file_count,
        track_count: selected.len() as u32,
        point_count,
        lat_min,
        lat_max,
        lon_min,
        lon_max,
    }
}

fn selected_tracks<'a>(ds: &'a Dataset, opts: &RenderOptions) -> Vec<&'a [[f64; 2]]> {
    deduped_tracks(
        ds,
        &opts.excluded_zips,
        opts.include_fit,
        opts.include_gpx,
        &opts.excluded_activities,
    )
    .into_iter()
    .map(|t| t.points.as_slice())
    .collect()
}

fn resolve_bounds(tracks: &[&[[f64; 2]]], region: &RegionSpec) -> Result<Bounds, String> {
    match region {
        RegionSpec::Named { name } => {
            let (lat, lon, miles) =
                named_region(name).ok_or_else(|| format!("Unknown region '{name}'"))?;
            Ok(Bounds::from_ul_miles(lat, lon, miles))
        }
        RegionSpec::Custom {
            ul_lat,
            ul_lon,
            miles,
        } => Ok(Bounds::from_ul_miles(*ul_lat, *ul_lon, *miles)),
        RegionSpec::Auto { padding_frac } => {
            let pts = tracks.iter().flat_map(|t| t.iter().copied());
            bounds_from_points(pts, *padding_frac)
                .ok_or_else(|| "No points available to auto-fit a region".into())
        }
        RegionSpec::View {
            ul_lat,
            ul_lon,
            br_lat,
            br_lon,
        } => Ok(Bounds::from_corners(*ul_lat, *ul_lon, *br_lat, *br_lon)),
    }
}

fn encode_png(pixels: &[u8], width: u32, height: u32, alpha: bool) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut buf, width, height);
        encoder.set_color(if alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("png header: {e}"))?;
        writer
            .write_image_data(pixels)
            .map_err(|e| format!("png data: {e}"))?;
    }
    Ok(buf)
}

pub fn render_dataset(
    ds: &mut Dataset,
    opts: &RenderOptions,
    mut progress: impl FnMut(&str),
) -> Result<RenderResult, String> {
    let width = opts.width.clamp(256, 8192);
    let height = opts.height.clamp(256, 8192);
    let background = Background::parse(&opts.background)
        .ok_or_else(|| format!("Unknown background '{}'", opts.background))?;
    let gradient = opts.gradient.to_gradient()?;
    let tracks = selected_tracks(ds, opts);
    if tracks.is_empty() {
        return Err("No tracks left after activity and file type filters.".into());
    }
    let bounds = resolve_bounds(&tracks, &opts.region)?;
    let miles = visible_miles(&tracks, bounds, opts.crop);

    let transparent = opts.output == Output::TransparentLayer;
    let encode = |pixels: Vec<u8>| -> Result<_, String> {
        if opts.output != Output::Print {
            return Ok((encode_png(&pixels, width, height, transparent)?, Vec::new()));
        }
        let (pixels, alpha) = apply_crop(pixels, width, height, opts.crop);
        let png = encode_png(&pixels, width, height, alpha)?;
        let tiff = encode_tiff_raw(&pixels, width, height, alpha)?;
        Ok((png, tiff))
    };

    match opts.algorithm {
        Algorithm::Heatmap => {
            progress("Splatting points…");
            let mut points = Vec::new();
            for track in &tracks {
                for p in *track {
                    if bounds.contains(p[0], p[1]) {
                        points.push(*p);
                    }
                }
            }
            if points.is_empty() {
                return Err("No points fall inside the selected region. Try Auto or a different named region.".into());
            }
            let density = render_density(
                &points,
                bounds,
                width,
                height,
                opts.sigma,
                opts.intensity_scale,
            );
            progress("Colorizing…");
            let rgb = if transparent {
                let mut rgba = Vec::with_capacity(density.len() * 4);
                for v in density {
                    let intensity = v as f64 / 255.0;
                    rgba.extend_from_slice(&gradient.eval_u8(intensity, 1.0));
                    rgba.push((255.0 * intensity.powf(0.2)).round() as u8);
                }
                rgba
            } else {
                background.colorize_heatmap(&density, &gradient)
            };
            let (png, tiff) = encode(rgb)?;
            Ok(RenderResult {
                miles,
                png,
                tiff,
                message: format!("{} points", points.len()),
                path_count: 0,
                point_count: points.len() as u32,
                max_visits: 0.0,
                bounds,
            })
        }
        Algorithm::CommonPaths => {
            let key = path_cache_key(opts);
            let reused = ds.path_cache.as_ref().and_then(|c| {
                if c.key == key && c.bounds.contains_bounds(&bounds) {
                    Some((c.polylines.clone(), c.weights.clone(), c.counts.clone()))
                } else {
                    None
                }
            });
            let (polylines, weights, counts) = if let Some(hit) = reused {
                progress("Recropping paths…");
                hit
            } else {
                progress("Filtering tracks…");
                let owned: Vec<Vec<[f64; 2]>> = tracks.iter().map(|t| t.to_vec()).collect();
                let filtered = filter_tracks_to_bounds(&owned, bounds, 2);
                if filtered.is_empty() {
                    return Err("No tracks fall inside the selected region. Try Auto or a different named region.".into());
                }
                let (origin_lat, origin_lon) = origin_from_tracks(&filtered)
                    .ok_or_else(|| "Could not compute projection origin".to_string())?;
                progress("Resampling…");
                let tracks_xy: Vec<Vec<[f64; 2]>> = filtered
                    .iter()
                    .map(|t| {
                        let xy: Vec<[f64; 2]> = t
                            .iter()
                            .map(|p| latlon_to_xy(p[0], p[1], origin_lat, origin_lon))
                            .collect();
                        resample_track(&xy, opts.sample_spacing_m)
                    })
                    .filter(|t| t.len() >= 2)
                    .collect();

                progress("Joining common paths…");
                let joined = path_joining::join_common_paths(
                    &tracks_xy,
                    opts.match_radius,
                    opts.min_heading_cos,
                    opts.min_stretch,
                );
                progress("Welding duplicate strands…");
                let joined = path_joining::weld_overlaps(
                    joined,
                    opts.merge_radius,
                    opts.min_heading_cos,
                    opts.weld_self_gap_m,
                    opts.min_stretch,
                );
                progress("Merging parallel paths…");
                let mut joined = path_joining::merge_parallel_paths(
                    joined,
                    opts.merge_radius,
                    opts.min_heading_cos,
                    opts.min_merge_coverage,
                );
                progress("Counting passes…");
                path_joining::count_passes(
                    &mut joined,
                    &tracks_xy,
                    opts.match_radius.max(opts.merge_radius),
                    opts.min_heading_cos,
                );
                let paths = path_joining::filter_paths(
                    joined,
                    opts.min_tracks,
                    opts.min_length_m,
                    opts.min_mean_weight,
                );
                if paths.is_empty() {
                    return Err(
                        "No common paths survived the filters. Lower min tracks or match radius."
                            .into(),
                    );
                }

                let mut polylines = Vec::with_capacity(paths.len());
                let mut weights = Vec::with_capacity(paths.len());
                let mut counts = Vec::with_capacity(paths.len());
                for path in &paths {
                    let poly: Vec<[f64; 2]> = path
                        .nodes
                        .iter()
                        .map(|n| xy_to_latlon(n.x, n.y, origin_lat, origin_lon))
                        .collect();
                    let w: Vec<f64> = path.nodes.iter().map(|n| n.weight).collect();
                    polylines.push(poly);
                    weights.push(w);
                    counts.push(path.track_count);
                }
                ds.path_cache = Some(PathCache {
                    key,
                    bounds,
                    polylines: polylines.clone(),
                    weights: weights.clone(),
                    counts: counts.clone(),
                });
                (polylines, weights, counts)
            };

            progress("Rasterizing…");
            let (rgb, max_visits) = rasterize_paths(
                &polylines,
                &weights,
                &counts,
                bounds,
                width,
                height,
                &gradient,
                (!transparent).then(|| background.fill_rgb()),
                opts.min_line_width,
                opts.max_line_width,
                opts.max_width_at,
                opts.antialias,
            );
            let (png, tiff) = encode(rgb)?;
            let n = polylines.len();
            Ok(RenderResult {
                miles,
                png,
                tiff,
                message: format!("{n} centerlines"),
                path_count: n as u32,
                point_count: 0,
                max_visits,
                bounds,
            })
        }
    }
}

pub fn parse_options_json(json: &str) -> Result<RenderOptions, String> {
    serde_json::from_str(json).map_err(|e| format!("Invalid options: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_strava_and_standalone_gpx_tracks() {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("export/activities.csv", options).unwrap();
        writeln!(
            zip,
            r#"Name,Activity Type,Filename
"Morning, outing",Run,activities/a.gpx"#
        )
        .unwrap();
        for (file, kind) in [("a", "walking"), ("b", "hiking"), ("c", "")] {
            zip.start_file(format!("export/activities/{file}.gpx"), options)
                .unwrap();
            writeln!(
                zip,
                r#"<gpx><trk><type>{kind}</type><trkseg>
                <trkpt lat="40" lon="-74"/><trkpt lat="41" lon="-75"/>
                </trkseg></trk></gpx>"#
            )
            .unwrap();
        }
        let data = zip.finish().unwrap().into_inner();
        let ds = load_tracks_from_zip(&data, |_| {}).unwrap();
        let counts = dataset_stats(&ds).activity_counts;
        assert_eq!(
            (counts["Run"], counts["Hike"], counts["Unknown"]),
            (1, 1, 1)
        );
        let mut opts =
            parse_options_json(r#"{"algorithm":"heatmap","region":{"type":"auto"}}"#).unwrap();
        assert_eq!(selected_tracks(&ds, &opts).len(), 3);
        let key = path_cache_key(&opts);
        opts.excluded_activities = vec!["Run".into(), "Unknown".into()];
        assert_ne!(key, path_cache_key(&opts));
        assert_eq!(selected_tracks(&ds, &opts).len(), 1);
        opts.include_gpx = false;
        assert!(selected_tracks(&ds, &opts).is_empty());
    }

    fn gpx_zip(name: &str, lat: f64, lon: f64) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(name, options).unwrap();
        writeln!(
            zip,
            r#"<gpx><trk><type>running</type><trkseg>
            <trkpt lat="{lat}" lon="{lon}"/><trkpt lat="{}" lon="{}"/>
            </trkseg></trk></gpx>"#,
            lat + 0.01,
            lon + 0.01
        )
        .unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn loads_nested_zip_and_dedups_across_sources() {
        use std::io::Write;
        let inner = gpx_zip("ride.gpx", 40.0, -74.0);
        let mut outer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        outer
            .start_file("DI_CONNECT/UploadedFiles_0-_Part1.zip", options)
            .unwrap();
        outer.write_all(&inner).unwrap();
        let nested = outer.finish().unwrap().into_inner();

        let first = gpx_zip("activities/a.gpx", 40.0, -74.0);
        let second = gpx_zip("activities/b.gpx", 41.0, -75.0);
        let ds = load_tracks_from_zips(
            &[
                ("strava.zip".into(), first),
                ("garmin.zip".into(), nested),
                ("extra.zip".into(), second),
            ],
            |_| {},
        )
        .unwrap();
        assert_eq!(ds.tracks.len(), 3);
        let stats = dataset_stats(&ds);
        assert_eq!(stats.track_count, 2);
        assert_eq!(stats.zip_counts["strava.zip"], 1);
        assert_eq!(stats.zip_counts["garmin.zip"], 1);
        assert_eq!(stats.zip_counts["extra.zip"], 1);

        let mut opts =
            parse_options_json(r#"{"algorithm":"heatmap","region":{"type":"auto"}}"#).unwrap();
        assert_eq!(selected_tracks(&ds, &opts).len(), 2);
        opts.excluded_zips = vec!["strava.zip".into()];
        assert_eq!(selected_tracks(&ds, &opts).len(), 2);
        opts.excluded_zips = vec!["garmin.zip".into(), "extra.zip".into()];
        assert_eq!(selected_tracks(&ds, &opts).len(), 1);
        let filtered = dataset_stats_with_zips(&ds, &["strava.zip".into()]);
        assert_eq!(filtered.track_count, 2);
    }

    #[test]
    fn heatmap_png_smoke() {
        let mut ds = Dataset {
            tracks: vec![Track {
                points: (0..40)
                    .map(|i| [40.35 + i as f64 * 0.001, -74.66 + i as f64 * 0.001])
                    .collect(),
                activity: "Run".into(),
                from_fit: true,
                source: "export.zip".into(),
            }],
            file_count: 1,
            path_cache: None,
        };
        let opts = parse_options_json(
            r##"{
                "algorithm": "heatmap",
                "region": {"type": "named", "name": "princeton"},
                "background": "black",
                "gradient": {"type": "custom", "stops": [{"t": 0, "color": "#00ffff"}, {"t": 1, "color": "#ff0000"}]},
                "width": 256,
                "height": 256
            }"##,
        )
        .unwrap();
        let result = render_dataset(&mut ds, &opts, |_| {}).unwrap();
        assert!(result.png.starts_with(&[137, 80, 78, 71]));
        assert!(result.point_count > 0);
    }

    /// An out-and-back must come out as one strand, not two, all the way
    /// through the real render path.
    #[test]
    fn common_paths_welds_out_and_back() {
        // North up a road, then back south ~15 m to the east.
        let mut points: Vec<[f64; 2]> = (0..120)
            .map(|i| [40.35 + i as f64 * 0.0002, -74.66])
            .collect();
        points.extend(
            (0..120)
                .rev()
                .map(|i| [40.35 + i as f64 * 0.0002, -74.66 + 0.00018]),
        );
        let mut ds = Dataset {
            tracks: vec![Track {
                points,
                activity: "Run".into(),
                from_fit: true,
                source: "export.zip".into(),
            }],
            file_count: 1,
            path_cache: None,
        };
        let opts = parse_options_json(
            r##"{
                "algorithm": "commonPaths",
                "region": {"type": "auto", "paddingFrac": 0.1},
                "width": 256,
                "height": 256,
                "minTracks": 1,
                "minLengthM": 5,
                "matchRadius": 20,
                "mergeRadius": 25,
                "minMergeCoverage": 0.5,
                "weldSelfGapM": 0
            }"##,
        )
        .unwrap();
        assert_eq!(opts.weld_self_gap_m, 0.0);
        let result = render_dataset(&mut ds, &opts, |_| {}).unwrap();
        assert!(result.png.starts_with(&[137, 80, 78, 71]));
        // Both legs fused, so the busiest node saw two passes.
        assert_eq!(result.max_visits, 2.0);
    }

    fn samsung_zip() -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(
            "samsunghealth_demo/com.samsung.shealth.exercise.20261230131852.csv",
            options,
        )
        .unwrap();
        writeln!(
            zip,
            "com.samsung.shealth.exercise,7014003,17\n\
             com.samsung.health.exercise.datauuid,com.samsung.health.exercise.exercise_type,com.samsung.health.exercise.location_data\n\
             run-1,1002,run-1.com.samsung.health.exercise.location_data.json\n\
             hike-1,13001,hike-1.com.samsung.health.exercise.location_data.json\n\
             empty-1,1001,empty-1.com.samsung.health.exercise.location_data.json"
        )
        .unwrap();
        zip.start_file(
            "samsunghealth_demo/jsons/com.samsung.shealth.exercise/r/run-1.com.samsung.health.exercise.location_data.json",
            options,
        )
        .unwrap();
        write!(
            zip,
            r#"[{{"start_time":1,"latitude":40.0,"longitude":-74.0}},{{"start_time":2,"latitude":40.1,"longitude":-74.1}}]"#
        )
        .unwrap();
        zip.start_file(
            "samsunghealth_demo/jsons/com.samsung.shealth.exercise/h/hike-1.com.samsung.health.exercise.location_data.json",
            options,
        )
        .unwrap();
        write!(
            zip,
            r#"[{{"start_time":1,"latitude":41.0,"longitude":-75.0}},{{"start_time":2,"latitude":41.1,"longitude":-75.1}}]"#
        )
        .unwrap();
        zip.start_file(
            "samsunghealth_demo/jsons/com.samsung.shealth.exercise/e/empty-1.com.samsung.health.exercise.location_data.json",
            options,
        )
        .unwrap();
        write!(zip, "[]").unwrap();
        zip.start_file(
            "samsunghealth_demo/jsons/com.samsung.shealth.exercise/r/run-1.location_data_internal.json",
            options,
        )
        .unwrap();
        write!(zip, r#"[{{"elapsed_time":1,"segment":0,"start_time":1}}]"#).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn loads_samsung_health_json_tracks() {
        let ds = load_tracks_from_named_zip(&samsung_zip(), "SamsungHealth.zip", |_| {}).unwrap();
        assert_eq!(ds.tracks.len(), 2);
        assert_eq!(ds.file_count, 2);
        let counts = dataset_stats(&ds).activity_counts;
        assert_eq!(counts["Run"], 1);
        assert_eq!(counts["Hike"], 1);
        assert!(ds.tracks.iter().all(|t| !t.from_fit && t.source == "SamsungHealth.zip"));
        assert_eq!(ds.tracks[0].points.len(), 2);
    }

    #[test]
    fn loads_real_samsung_health_zip_if_present() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../SamsungHealth.zip");
        if !path.exists() {
            return;
        }
        let bytes = std::fs::read(&path).expect("read SamsungHealth.zip");
        let ds = load_tracks_from_named_zip(&bytes, "SamsungHealth.zip", |_| {}).unwrap();
        let stats = dataset_stats(&ds);
        eprintln!(
            "SamsungHealth.zip: {} files, {} GPS tracks, activities {:?}",
            stats.file_count, stats.track_count, stats.activity_counts
        );
        assert!(
            stats.track_count >= 2,
            "expected GPS tracks in SamsungHealth.zip, got {}",
            stats.track_count
        );
        assert!(stats.point_count > stats.track_count);
    }

    #[test]
    fn view_region_parses() {
        let opts = parse_options_json(
            r#"{"algorithm":"heatmap","region":{"type":"view","ulLat":40.5,"ulLon":-74.8,"brLat":40.3,"brLon":-74.6}}"#,
        )
        .unwrap();
        match opts.region {
            RegionSpec::View { ul_lat, br_lon, .. } => {
                assert!((ul_lat - 40.5).abs() < 1e-9);
                assert!((br_lon + 74.6).abs() < 1e-9);
            }
            other => panic!("expected view, got {other:?}"),
        }
    }
}
