fitcoords
========

This crate provides a small FIT coordinate parser and exposes two optional public APIs:

- Python extension module via `pyo3`/`maturin` (feature: `python`)
- WebAssembly/JavaScript bindings via `wasm-bindgen` (feature: `wasm`)

Build and usage
---------------

Python (maturin)

1. Install maturin in your Python environment:

```
pip install maturin
```

2. Build and install the extension into your active Python environment (enables the `python` feature):

```
maturin develop --release --features python
```

3. Example usage in Python:

```python
import fitcoords
arr = fitcoords.parse_fit_to_numpy("/path/to/file.fit")  # numpy array shape (N,2)

# Path joining: list of (N,2) arrays in local meters -> averaged centerlines
paths = fitcoords.join_common_paths(tracks_xy, match_radius=25.0)
# each item: {"xy": (N,2), "weights": (N,), "track_count": int}
```

Web / Browser (wasm-bindgen)

The React app in `../react` builds this crate into `react/src/wasm`:

```
cd react && npm run build:wasm && npm run dev
```

That exposes `load_export` (parse a Strava/Garmin zip in memory) and `render_loaded`
(heatmap splat or common-path joining → PNG). Backgrounds are `black` / `white` and
are meant to grow as new `Background` variants in `src/background.rs`.

Low-level FIT helpers still exist:

```javascript
import init, { parse_fit_bytes, parse_fit_urls } from './pkg/fitcoords.js';
await init();

const arrayBuffer = await file.arrayBuffer();
const coordsFlat = parse_fit_bytes(new Uint8Array(arrayBuffer)); // Float32Array [lat, lon, ...]
```

Notes
-----

- The crate's default Cargo features are empty; enable `python` or `wasm` as needed.
- When switching to ignore `rust/target` in git, remove cached files:

```
git rm -r --cached rust/target
```

License
-------

MIT (or whatever your project uses)

