pub mod background;
pub mod crop;
pub mod geo;
pub mod gradient;
pub mod heatmap;
pub mod parse_fit;
pub mod parse_gpx;
pub mod parse_samsung;
pub mod path_joining;
pub mod pipeline;
pub mod raster;
pub mod tiff;

#[cfg(feature = "python")]
use ndarray::Array2;
#[cfg(feature = "python")]
use numpy::{IntoPyArray, PyArray1, PyArray2, PyReadonlyArray2};
#[cfg(feature = "python")]
use pyo3::prelude::*;
#[cfg(feature = "python")]
use pyo3::types::{PyDict, PyList};
#[cfg(feature = "python")]
use std::fs;
#[cfg(feature = "python")]
use std::path::Path;

// ----------------------------- Python bindings -----------------------------
#[cfg(feature = "python")]
#[pyfunction]
fn parse_fit_to_numpy<'py>(py: Python<'py>, path: &str) -> PyResult<Bound<'py, PyArray2<f32>>> {
    let coords = parse_fit::parse_fit_coords_from_path(path)
        .map_err(|e| pyo3::exceptions::PyIOError::new_err(e.to_string()))?;

    let n = coords.len();
    let mut flat: Vec<f32> = Vec::with_capacity(n * 2);
    for [lat, lon] in coords {
        flat.push(lat as f32);
        flat.push(lon as f32);
    }

    let arr: Array2<f32> = Array2::from_shape_vec((n, 2), flat)
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
    Ok(arr.into_pyarray(py))
}

#[cfg(feature = "python")]
#[pyfunction]
fn parse_fit_dir_to_numpy<'py>(py: Python<'py>, dir_path: &str) -> PyResult<Bound<'py, PyArray2<f32>>> {
    let p = Path::new(dir_path);
    let entries = fs::read_dir(p)
        .map_err(|e| pyo3::exceptions::PyIOError::new_err(e.to_string()))?;

    let mut flat: Vec<f32> = Vec::with_capacity(1 << 20);
    let mut n: usize = 0;

    for entry in entries {
        let entry = match entry { Ok(e) => e, Err(_) => continue };
        let path = entry.path();
        if !path.is_file() { continue; }
        let is_fit = path.extension()
            .and_then(|s| s.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("fit"))
            .unwrap_or(false);
        if !is_fit { continue; }

        if let Ok(coords) = parse_fit::parse_fit_coords_from_path(&path) {
            n += coords.len();
            for [lat, lon] in coords {
                flat.push(lat as f32);
                flat.push(lon as f32);
            }
        }
    }

    let arr: Array2<f32> = Array2::from_shape_vec((n, 2), flat)
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
    Ok(arr.into_pyarray(py))
}

/// Join resampled tracks (list of (N,2) float arrays in local meters) into
/// averaged common paths. Returns a list of dicts with keys:
/// `xy` (N,2), `weights` (N,), `track_count` (int).
#[cfg(feature = "python")]
#[pyfunction]
#[pyo3(signature = (tracks, match_radius=25.0, min_heading_cos=0.5, min_stretch=3, min_track_count=1, min_length_m=0.0, min_mean_weight=1.0, merge_radius=25.0, min_merge_coverage=0.5, weld_self_gap_m=0.0))]
fn join_common_paths<'py>(
    py: Python<'py>,
    tracks: &Bound<'py, PyList>,
    match_radius: f64,
    min_heading_cos: f64,
    min_stretch: usize,
    min_track_count: u32,
    min_length_m: f64,
    min_mean_weight: f64,
    merge_radius: f64,
    min_merge_coverage: f64,
    weld_self_gap_m: f64,
) -> PyResult<Bound<'py, PyList>> {
    let mut rust_tracks: Vec<Vec<[f64; 2]>> = Vec::with_capacity(tracks.len());
    for item in tracks.iter() {
        let arr: PyReadonlyArray2<f64> = item.extract()?;
        let view = arr.as_array();
        if view.ncols() < 2 {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "each track must have shape (N, 2)",
            ));
        }
        let mut pts = Vec::with_capacity(view.nrows());
        for row in view.rows() {
            pts.push([row[0], row[1]]);
        }
        rust_tracks.push(pts);
    }

    let paths = py.allow_threads(|| {
        let joined =
            path_joining::join_common_paths(&rust_tracks, match_radius, min_heading_cos, min_stretch);
        let joined =
            path_joining::weld_overlaps(joined, merge_radius, min_heading_cos, weld_self_gap_m, min_stretch);
        let mut joined = path_joining::merge_parallel_paths(
            joined,
            merge_radius,
            min_heading_cos,
            min_merge_coverage,
        );
        path_joining::count_passes(
            &mut joined,
            &rust_tracks,
            match_radius.max(merge_radius),
            min_heading_cos,
        );
        path_joining::filter_paths(joined, min_track_count, min_length_m, min_mean_weight)
    });

    let out = PyList::empty(py);
    for path in paths {
        let n = path.nodes.len();
        let mut xy_flat = Vec::with_capacity(n * 2);
        let mut weights = Vec::with_capacity(n);
        for node in &path.nodes {
            xy_flat.push(node.x);
            xy_flat.push(node.y);
            weights.push(node.weight);
        }
        let xy: Array2<f64> = Array2::from_shape_vec((n, 2), xy_flat)
            .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        let dict = PyDict::new(py);
        dict.set_item("xy", xy.into_pyarray(py))?;
        dict.set_item("weights", PyArray1::from_vec(py, weights))?;
        dict.set_item("track_count", path.track_count)?;
        out.append(dict)?;
    }
    Ok(out)
}

#[cfg(feature = "python")]
#[pymodule]
fn fitcoords(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(parse_fit_to_numpy, m)?)?;
    m.add_function(wrap_pyfunction!(parse_fit_dir_to_numpy, m)?)?;
    m.add_function(wrap_pyfunction!(join_common_paths, m)?)?;
    Ok(())
}

// ---------------------------- WASM bindings --------------------------------
#[cfg(feature = "wasm")]
use wasm_bindgen::prelude::*;
#[cfg(feature = "wasm")]
use wasm_bindgen::JsCast;
#[cfg(feature = "wasm")]
use wasm_bindgen_futures::JsFuture;
#[cfg(feature = "wasm")]
use js_sys::{Array, Float32Array, Uint8Array};
#[cfg(feature = "wasm")]
use web_sys::{window, Response};

#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn parse_fit_bytes(bytes: &[u8]) -> Float32Array {
    let coords = parse_fit::parse_fit_coords(bytes);
    let mut flat: Vec<f32> = Vec::with_capacity(coords.len() * 2);
    for [lat, lon] in coords {
        flat.push(lat as f32);
        flat.push(lon as f32);
    }
    Float32Array::from(flat.as_slice())
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub async fn parse_fit_urls(urls: Array) -> Result<Float32Array, JsValue> {
    let win = window().ok_or_else(|| JsValue::from_str("no global window"))?;
    let mut flat: Vec<f32> = Vec::with_capacity(1 << 20);

    for url_val in urls.iter() {
        let url = url_val
            .as_string()
            .ok_or_else(|| JsValue::from_str("urls must be strings"))?;

        let resp_value = JsFuture::from(win.fetch_with_str(&url)).await?;
        let resp: Response = resp_value.dyn_into()?;
        if !resp.ok() { continue; }

        let buf_promise = resp.array_buffer()?;
        let buf = JsFuture::from(buf_promise).await?;
        let u8arr = Uint8Array::new(&buf);
        let mut bytes = vec![0u8; u8arr.length() as usize];
        u8arr.copy_to(&mut bytes[..]);

        let coords = parse_fit::parse_fit_coords(&bytes);
        for [lat, lon] in coords {
            flat.push(lat as f32);
            flat.push(lon as f32);
        }
    }

    Ok(Float32Array::from(flat.as_slice()))
}

#[cfg(feature = "wasm")]
use std::cell::RefCell;

#[cfg(feature = "wasm")]
thread_local! {
    static DATASET: RefCell<Option<pipeline::Dataset>> = RefCell::new(None);
}

#[cfg(feature = "wasm")]
fn call_progress(progress: &Option<js_sys::Function>, msg: &str) {
    if let Some(f) = progress {
        let _ = f.call1(&JsValue::NULL, &JsValue::from_str(msg));
    }
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub struct LoadStats {
    activity_counts: String,
    zip_counts: String,
    file_count: u32,
    track_count: u32,
    point_count: u32,
    lat_min: f64,
    lat_max: f64,
    lon_min: f64,
    lon_max: f64,
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
impl LoadStats {
    #[wasm_bindgen(getter)]
    pub fn activity_counts(&self) -> String {
        self.activity_counts.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn zip_counts(&self) -> String {
        self.zip_counts.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn file_count(&self) -> u32 {
        self.file_count
    }
    #[wasm_bindgen(getter)]
    pub fn track_count(&self) -> u32 {
        self.track_count
    }
    #[wasm_bindgen(getter)]
    pub fn point_count(&self) -> u32 {
        self.point_count
    }
    #[wasm_bindgen(getter)]
    pub fn lat_min(&self) -> f64 {
        self.lat_min
    }
    #[wasm_bindgen(getter)]
    pub fn lat_max(&self) -> f64 {
        self.lat_max
    }
    #[wasm_bindgen(getter)]
    pub fn lon_min(&self) -> f64 {
        self.lon_min
    }
    #[wasm_bindgen(getter)]
    pub fn lon_max(&self) -> f64 {
        self.lon_max
    }
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub struct RenderOutput {
    miles: f64,
    png: Vec<u8>,
    tiff: Vec<u8>,
    message: String,
    path_count: u32,
    point_count: u32,
    max_visits: f64,
    ul_lat: f64,
    ul_lon: f64,
    br_lat: f64,
    br_lon: f64,
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
impl RenderOutput {
    #[wasm_bindgen(getter)]
    pub fn miles(&self) -> f64 {
        self.miles
    }
    #[wasm_bindgen(getter)]
    pub fn png(&self) -> Uint8Array {
        Uint8Array::from(self.png.as_slice())
    }
    #[wasm_bindgen(getter)]
    pub fn tiff(&self) -> Uint8Array {
        Uint8Array::from(self.tiff.as_slice())
    }
    #[wasm_bindgen(getter)]
    pub fn message(&self) -> String {
        self.message.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn path_count(&self) -> u32 {
        self.path_count
    }
    #[wasm_bindgen(getter)]
    pub fn point_count(&self) -> u32 {
        self.point_count
    }
    #[wasm_bindgen(getter)]
    pub fn max_visits(&self) -> f64 {
        self.max_visits
    }
    #[wasm_bindgen(getter)]
    pub fn ul_lat(&self) -> f64 {
        self.ul_lat
    }
    #[wasm_bindgen(getter)]
    pub fn ul_lon(&self) -> f64 {
        self.ul_lon
    }
    #[wasm_bindgen(getter)]
    pub fn br_lat(&self) -> f64 {
        self.br_lat
    }
    #[wasm_bindgen(getter)]
    pub fn br_lon(&self) -> f64 {
        self.br_lon
    }
}

#[cfg(feature = "wasm")]
fn wasm_stats(stats: pipeline::LoadStats) -> LoadStats {
    LoadStats {
        activity_counts: serde_json::to_string(&stats.activity_counts).unwrap(),
        zip_counts: serde_json::to_string(&stats.zip_counts).unwrap(),
        file_count: stats.file_count,
        track_count: stats.track_count,
        point_count: stats.point_count,
        lat_min: stats.lat_min,
        lat_max: stats.lat_max,
        lon_min: stats.lon_min,
        lon_max: stats.lon_max,
    }
}

/// Parse a Strava/Garmin/Samsung Health export zip into memory.
#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn load_export(zip_bytes: &[u8], progress: Option<js_sys::Function>) -> Result<LoadStats, JsValue> {
    load_exports("[\"export.zip\"]", {
        let array = js_sys::Array::new();
        array.push(&js_sys::Uint8Array::from(zip_bytes));
        array
    }, progress)
}

/// Parse one or more export zips, keeping the source name of each track.
#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn load_exports(
    names_json: &str,
    zips: js_sys::Array,
    progress: Option<js_sys::Function>,
) -> Result<LoadStats, JsValue> {
    console_error_panic_hook::set_once();
    let names: Vec<String> = serde_json::from_str(names_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid zip names: {e}")))?;
    if names.len() != zips.length() as usize {
        return Err(JsValue::from_str("Zip names and files do not match"));
    }
    let mut loaded = Vec::with_capacity(names.len());
    for (i, name) in names.into_iter().enumerate() {
        let value = zips.get(i as u32);
        let bytes = js_sys::Uint8Array::new(&value).to_vec();
        loaded.push((name, bytes));
    }
    let ds = pipeline::load_tracks_from_zips(&loaded, |msg| call_progress(&progress, msg))
        .map_err(|e| JsValue::from_str(&e))?;
    let stats = pipeline::dataset_stats(&ds);
    DATASET.with(|slot| {
        *slot.borrow_mut() = Some(ds);
    });
    Ok(wasm_stats(stats))
}

/// Recompute activity counts after zip checkboxes change.
#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn current_stats(excluded_zips_json: &str) -> Result<LoadStats, JsValue> {
    let excluded: Vec<String> = serde_json::from_str(excluded_zips_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid zip filter: {e}")))?;
    DATASET.with(|slot| {
        let ds = slot.borrow();
        let ds = ds
            .as_ref()
            .ok_or_else(|| JsValue::from_str("Load a zip before rendering"))?;
        Ok(wasm_stats(pipeline::dataset_stats_with_zips(ds, &excluded)))
    })
}

/// Encode the final browser composition, including any transparent crop.
#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn print_tiff(rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, JsValue> {
    tiff::encode_tiff_raw(rgba, width, height, true).map_err(|e| JsValue::from_str(&e))
}

/// Render the previously loaded export with JSON options from the UI.
#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn render_loaded(options_json: &str, progress: Option<js_sys::Function>) -> Result<RenderOutput, JsValue> {
    console_error_panic_hook::set_once();
    let opts = pipeline::parse_options_json(options_json).map_err(|e| JsValue::from_str(&e))?;
    DATASET.with(|slot| {
        let mut ds = slot.borrow_mut();
        let ds = ds
            .as_mut()
            .ok_or_else(|| JsValue::from_str("Load a zip before rendering"))?;
        let result = pipeline::render_dataset(ds, &opts, |msg| call_progress(&progress, msg))
            .map_err(|e| JsValue::from_str(&e))?;
        Ok(RenderOutput {
            miles: result.miles,
            png: result.png,
            tiff: result.tiff,
            message: result.message,
            path_count: result.path_count,
            point_count: result.point_count,
            max_visits: result.max_visits,
            ul_lat: result.bounds.ul_lat,
            ul_lon: result.bounds.ul_lon,
            br_lat: result.bounds.br_lat,
            br_lon: result.bounds.br_lon,
        })
    })
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn drop_export() {
    DATASET.with(|slot| {
        *slot.borrow_mut() = None;
    });
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn region_names() -> Array {
    let out = Array::new();
    for name in geo::region_names() {
        out.push(&JsValue::from_str(name));
    }
    out
}

#[cfg(feature = "wasm")]
#[wasm_bindgen]
pub fn gradient_names() -> Array {
    let out = Array::new();
    for name in gradient::Gradient::preset_names() {
        out.push(&JsValue::from_str(name));
    }
    out
}


