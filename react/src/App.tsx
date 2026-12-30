import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type PointerEvent } from 'react'
import { BACKGROUND_PRESETS, normalizeHex } from './backgrounds'
import ZipPicker from './ZipPicker'
import GradientEditor from './GradientEditor'
import NumberField from './NumberField'
import {
  expandView,
  loadStoredOptions,
  NAMED_REGIONS,
  saveStoredOptions,
  panView,
  viewFromFracs,
  ZOOM_OUT_FACTOR,
  type LoadStats,
  type RenderOptions,
  type RegionSpec,
  type ViewBounds,
} from './options'
import {
  defaultExportName,
  pickAndLoadProject,
  sanitizeExportName,
  saveProject,
} from './projectIO'
import type { WorkerRequest, WorkerResponse } from './workerProtocol'
import PrintControls from './PrintControls'
import ArtworkLayer from './ArtworkLayer'
import { useWheelZoom } from './useWheelZoom'
import './App.css'

function formatCount(n: number) {
  return n.toLocaleString()
}

function regionSelectValue(region: RegionSpec) {
  if (region.type === 'auto') return 'auto'
  if (region.type === 'custom') return 'custom'
  if (region.type === 'view') return 'view'
  return region.name
}

const MIN_DRAG_PX = 24
const ZOOM_STEP = 1.1

function squareFromDrag(
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  maxW: number,
  maxH: number,
) {
  const sx = x1 < x0 ? -1 : 1
  const sy = y1 < y0 ? -1 : 1
  let side = Math.max(Math.abs(x1 - x0), Math.abs(y1 - y0))
  side = Math.min(side, sx > 0 ? maxW - x0 : x0, sy > 0 ? maxH - y0 : y0)
  return {
    x: sx > 0 ? x0 : x0 - side,
    y: sy > 0 ? y0 : y0 - side,
    size: side,
  }
}

export default function App() {
  const workerRef = useRef<Worker | null>(null)
  const previewUrlRef = useRef<string | null>(null)
  const pngBufferRef = useRef<ArrayBuffer | null>(null)
  const tiffBufferRef = useRef<ArrayBuffer | null>(null)
  const autoRender = useRef(false)
  const lastRenderedKeyRef = useRef<string | null>(null)
  const inFlightKeyRef = useRef<string | null>(null)

  const [options, setOptions] = useState<RenderOptions>(loadStoredOptions)
  const [exportName, setExportName] = useState(() =>
    defaultExportName(loadStoredOptions()),
  )
  const [stats, setStats] = useState<LoadStats | null>(null)
  const [loadedNames, setLoadedNames] = useState<string[]>([])
  const [loadGeneration, setLoadGeneration] = useState(0)
  const loadedFilesRef = useRef<File[]>([])
  const [busy, setBusy] = useState(false)
  const [status, setStatus] = useState('Drop one or more Strava, Garmin, or Samsung Health export zips to begin.')
  const [error, setError] = useState<string | null>(null)
  const [previewUrl, setPreviewUrl] = useState<string | null>(null)
  const [renderNote, setRenderNote] = useState<string | null>(null)
  const [mileage, setMileage] = useState('')
  const [movingArt, setMovingArt] = useState(false)
  const [readyKey, setReadyKey] = useState<string | null>(null)
  const [viewBounds, setViewBounds] = useState<ViewBounds | null>(null)
  const [marquee, setMarquee] = useState<{ x: number; y: number; size: number } | null>(null)
  const [panOffset, setPanOffset] = useState<{ x: number; y: number } | null>(null)
  const [shiftDown, setShiftDown] = useState(false)
  const cropDragRef = useRef<{
    pointerId: number
    mode: 'crop' | 'pan'
    x0: number
    y0: number
    w: number
    h: number
  } | null>(null)

  const activities = Object.entries(stats?.activityCounts ?? {}).sort((a, b) => b[1] - a[1])
  const included = activities.filter(([name]) => !options.excludedActivities.includes(name))
  const zips = Object.entries(stats?.zipCounts ?? {}).sort((a, b) => a[0].localeCompare(b[0]))
  const includedZips = zips.filter(([name]) => !options.excludedZips.includes(name))
  const optionsKey = JSON.stringify(options)

  const patch = useCallback((partial: Partial<RenderOptions>) => {
    setOptions((prev) => ({ ...prev, ...partial }))
  }, [])

  const { frameRef, scrolling, timer, zoomPending, resetZoom, zoomBy } = useWheelZoom(viewBounds, patch)
  const latestKey = useRef(optionsKey)
  useLayoutEffect(() => {
    latestKey.current = optionsKey
  }, [optionsKey])

  useEffect(() => {
    saveStoredOptions(options)
  }, [options])

  const endDrag = useCallback((pointerId?: number) => {
    const drag = cropDragRef.current
    if (!drag || (pointerId !== undefined && drag.pointerId !== pointerId)) return
    cropDragRef.current = null
    setMarquee(null)
    setPanOffset(null)
    const frame = frameRef.current
    if (frame?.hasPointerCapture(drag.pointerId)) frame.releasePointerCapture(drag.pointerId)
    return drag
  }, [frameRef])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Shift') setShiftDown(e.type === 'keydown')
      if (e.key === 'Escape' && e.type === 'keydown' && cropDragRef.current) {
        e.preventDefault()
        endDrag()
      }
    }
    const clear = () => {
      setShiftDown(false)
      endDrag()
    }
    window.addEventListener('keydown', onKey)
    window.addEventListener('keyup', onKey)
    window.addEventListener('blur', clear)
    return () => {
      window.removeEventListener('keydown', onKey)
      window.removeEventListener('keyup', onKey)
      window.removeEventListener('blur', clear)
    }
  }, [endDrag])

  useEffect(() => {
    const worker = new Worker(new URL('./renderWorker.ts', import.meta.url), {
      type: 'module',
    })
    workerRef.current = worker
    function fail(message: string) {
      resetZoom()
      lastRenderedKeyRef.current = inFlightKeyRef.current
      inFlightKeyRef.current = null
      setError(message)
      setBusy(false)
    }
    worker.onmessage = async (event: MessageEvent<WorkerResponse>) => {
      const msg = event.data
      if (msg.type === 'progress') {
        setStatus(msg.message)
        return
      }
      if (msg.type === 'loaded' || msg.type === 'stats') {
        setStats(msg.stats)
        if (msg.type === 'loaded') {
          setBusy(false)
          setLoadGeneration(value => value + 1)
        }
        setStatus(
          `${formatCount(msg.stats.fileCount)} files · ${formatCount(msg.stats.trackCount)} tracks · ${formatCount(msg.stats.pointCount)} points`,
        )
        return
      }
      const stale = () => timer.current || latestKey.current !== inFlightKeyRef.current
      if (inFlightKeyRef.current && stale()) {
        inFlightKeyRef.current = null
        setBusy(false)
        return
      }
      if (msg.type === 'rendered') {
        // Keep the transformed preview in place until its replacement can be painted.
        const url = URL.createObjectURL(msg.preview ?? new Blob([msg.png], { type: 'image/png' }))
        const image = new Image()
        image.src = url
        try {
          await image.decode()
        } catch {
          URL.revokeObjectURL(url)
          fail('Could not decode the map preview.')
          return
        }
        if (stale() || workerRef.current !== worker) {
          URL.revokeObjectURL(url)
          inFlightKeyRef.current = null
          setBusy(false)
          return
        }
        if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current)
        previewUrlRef.current = url
        pngBufferRef.current = msg.png
        tiffBufferRef.current = msg.tiff
        setPreviewUrl(url)
        setReadyKey(inFlightKeyRef.current)
        lastRenderedKeyRef.current = inFlightKeyRef.current
        inFlightKeyRef.current = null
        setRenderNote(msg.message)
        setMileage(msg.mileage)
        setViewBounds(msg.view)
        setBusy(false)
        setStatus('Render complete.')
        return
      }
      if (msg.type === 'error') fail(msg.message)
    }
    worker.onerror = (event) => fail(event.message || 'Worker failed to start.')
    return () => {
      workerRef.current = null
      worker.terminate()
      if (previewUrlRef.current) URL.revokeObjectURL(previewUrlRef.current)
    }
  }, [timer, resetZoom])

  const send = useCallback((msg: WorkerRequest, transfer?: Transferable[]) => {
    workerRef.current?.postMessage(msg, transfer ?? [])
  }, [])

  const requestRender = useCallback(
    (next: RenderOptions) => {
      autoRender.current = true
      const key = JSON.stringify(next)
      inFlightKeyRef.current = key
      setError(null)
      setBusy(true)
      setStatus('Rendering…')
      send({ type: 'render', options: next })
    },
    [send],
  )

  const loadZips = useCallback(
    async (files: File[]) => {
      autoRender.current = false
      lastRenderedKeyRef.current = null
      inFlightKeyRef.current = null
      setError(null)
      setStats(null)
      setPreviewUrl(null)
      setRenderNote(null)
      setReadyKey(null)
      setViewBounds(null)
      setMarquee(null)
      setPanOffset(null)
      setBusy(true)
      setStatus(files.length > 1 ? 'Reading zips…' : 'Reading zip…')
      if (previewUrlRef.current) {
        URL.revokeObjectURL(previewUrlRef.current)
        previewUrlRef.current = null
      }
      pngBufferRef.current = null
      tiffBufferRef.current = null
      try {
        const merged = [...loadedFilesRef.current]
        for (const file of files) {
          const index = merged.findIndex(existing => existing.name === file.name)
          if (index >= 0) merged[index] = file
          else merged.push(file)
        }
        loadedFilesRef.current = merged
        setLoadedNames(merged.map(file => file.name))
        const buffers = await Promise.all(merged.map(file => file.arrayBuffer()))
        send({ type: 'load', zips: buffers, names: merged.map(file => file.name) }, buffers)
        patch({ excludedZips: options.excludedZips.filter(name => merged.some(file => file.name === name)) })
      } catch {
        setError('Could not read the ZIP. Select the file again.')
        setBusy(false)
      }
    },
    [options.excludedZips, patch, send],
  )

  const onRender = useCallback(() => {
    if (!stats) return
    requestRender(options)
  }, [options, requestRender, stats])

  useEffect(() => {
    if (!loadGeneration) return
    send({ type: 'stats', excludedZips: options.excludedZips })
  }, [loadGeneration, options.excludedZips, send])

  useEffect(() => {
    if (!stats || !included.length || !includedZips.length || !autoRender.current || busy || scrolling) return
    if (optionsKey === lastRenderedKeyRef.current) return

    const delay = options.region.type === 'view' && zoomPending.current ? 0 : 120
    const pending = window.setTimeout(() => requestRender(options), delay)
    return () => window.clearTimeout(pending)
  }, [busy, included.length, includedZips.length, options, optionsKey, requestRender, stats, scrolling, zoomPending])

  const onSave = useCallback(async () => {
    const png = pngBufferRef.current
    const tiff = tiffBufferRef.current
    if (!png || !tiff) return
    const name = sanitizeExportName(exportName)
    try {
      const mode = await saveProject({
        exportName: name,
        png,
        tiff,
        options,
        viewBounds,
      })
      setStatus(
        mode === 'directory'
          ? `Saved ${name}/ with PNG, TIFF, and settings.`
          : `Saved ${name}.zip (unzip for folder).`,
      )
      setError(null)
    } catch (err) {
      if (err instanceof DOMException && err.name === 'AbortError') return
      setError(err instanceof Error ? err.message : 'Could not save project.')
    }
  }, [exportName, options, viewBounds])

  const onLoad = useCallback(async () => {
    try {
      const loaded = await pickAndLoadProject()
      setOptions(loaded.options)
      if (loaded.exportName) setExportName(loaded.exportName)
      setError(null)
      setStatus('Loaded settings.')
    } catch (err) {
      if (err instanceof DOMException && err.name === 'AbortError') return
      setError(err instanceof Error ? err.message : 'Could not load settings.')
    }
  }, [])

  const onZoomOut = useCallback(() => {
    if (!viewBounds) return
    patch({ region: expandView(viewBounds) })
  }, [patch, viewBounds])

  const onCropPointerDown = useCallback(
    (e: PointerEvent<HTMLDivElement>) => {
      if (busy || scrolling || movingArt || !viewBounds || e.button !== 0 || cropDragRef.current) return
      const frame = e.currentTarget
      const r = frame.getBoundingClientRect()
      if (r.width < 8 || r.height < 8) return
      const x = e.clientX - r.left
      const y = e.clientY - r.top
      if (x < 0 || y < 0 || x > r.width || y > r.height) return
      e.preventDefault()
      frame.setPointerCapture(e.pointerId)
      const mode = e.shiftKey ? 'pan' : 'crop'
      cropDragRef.current = {
        pointerId: e.pointerId,
        mode,
        x0: x,
        y0: y,
        w: r.width,
        h: r.height,
      }
      if (mode === 'crop') setMarquee({ x, y, size: 0 })
      else setPanOffset({ x: 0, y: 0 })
    },
    [busy, scrolling, movingArt, viewBounds],
  )

  const onCropPointerMove = useCallback((e: PointerEvent<HTMLDivElement>) => {
    const drag = cropDragRef.current
    if (!drag || e.pointerId !== drag.pointerId) return
    const r = e.currentTarget.getBoundingClientRect()
    const x1 = e.clientX - r.left
    const y1 = e.clientY - r.top
    if (drag.mode === 'pan') {
      setPanOffset({ x: x1 - drag.x0, y: y1 - drag.y0 })
      return
    }
    const cx = Math.min(drag.w, Math.max(0, x1))
    const cy = Math.min(drag.h, Math.max(0, y1))
    setMarquee(squareFromDrag(drag.x0, drag.y0, cx, cy, drag.w, drag.h))
  }, [])

  const onCropPointerUp = useCallback(
    (e: PointerEvent<HTMLDivElement>) => {
      const drag = endDrag(e.pointerId)
      if (!drag || !viewBounds) return
      const r = e.currentTarget.getBoundingClientRect()
      const x1 = e.clientX - r.left
      const y1 = e.clientY - r.top
      if (drag.mode === 'pan') {
        const dx = x1 - drag.x0
        const dy = y1 - drag.y0
        if (Math.hypot(dx, dy) < 4) return
        patch({ region: panView(viewBounds, dx / drag.w, dy / drag.h) })
        return
      }
      const cx = Math.min(drag.w, Math.max(0, x1))
      const cy = Math.min(drag.h, Math.max(0, y1))
      const box = squareFromDrag(drag.x0, drag.y0, cx, cy, drag.w, drag.h)
      if (box.size < MIN_DRAG_PX) return
      patch({
        region: viewFromFracs(
          viewBounds,
          box.x / drag.w,
          box.y / drag.h,
          (box.x + box.size) / drag.w,
          (box.y + box.size) / drag.h,
        ),
      })
    },
    [endDrag, patch, viewBounds],
  )

  const regionValue = regionSelectValue(options.region)
  const customRegion =
    options.region.type === 'custom'
      ? options.region
      : { ulLat: 40.430217, ulLon: -74.767882, miles: 12 }

  const extent = useMemo(() => {
    if (!stats) return null
    return `Lat ${stats.latMin.toFixed(3)} to ${stats.latMax.toFixed(3)} · Lon ${stats.lonMin.toFixed(3)} to ${stats.lonMax.toFixed(3)}`
  }, [stats])

  return (
    <div className="app">
      <aside className="panel">
        <header className="brand">
          <p className="eyebrow">Activity art</p>
          <h1>Heatmap studio</h1>
          <p className="lede">Turn your GPS tracks into a map for print.</p>
        </header>

        <ZipPicker busy={busy} loaded={!!stats} names={loadedNames} onLoad={loadZips} />

        <p role="status" className={`status ${error ? 'err' : ''}`}>{error ?? status}</p>
        {extent && <p className="extent">{extent}</p>}

        {stats && zips.length > 0 && (
          <fieldset className="activities">
            <legend>Export zips</legend>
            <div className="activity-row">
              <span>{formatCount(includedZips.length)} of {formatCount(zips.length)} zips</span>
              <button type="button" onClick={() => patch({ excludedZips: [] })}>Select all</button>
            </div>
            {zips.map(([name, count]) => (
              <div className="activity-row" key={name}>
                <label>
                  <input type="checkbox" checked={!options.excludedZips.includes(name)}
                    onChange={e => patch({ excludedZips: e.target.checked
                      ? options.excludedZips.filter(value => value !== name)
                      : [...options.excludedZips, name] })}
                  />
                  {name} ({formatCount(count)})
                </label>
                {zips.length > 1 && (
                  <button type="button" aria-label={`Only ${name}`}
                    onClick={() => patch({ excludedZips: zips.map(([zip]) => zip).filter(zip => zip !== name) })}>
                    Only
                  </button>
                )}
              </div>
            ))}
            {!includedZips.length && <span role="status">Select at least one zip.</span>}
          </fieldset>
        )}

        {stats && (
          <fieldset className="activities">
            <legend>Activity types</legend>
            <div className="activity-row">
              <span>{formatCount(included.reduce((sum, [, count]) => sum + count, 0))} of {formatCount(stats.trackCount)} tracks</span>
              <button type="button" onClick={() => patch({ excludedActivities: [] })}>Select all</button>
            </div>
            {activities.map(([name, count]) => (
              <div className="activity-row" key={name}>
                <label>
                  <input type="checkbox" checked={!options.excludedActivities.includes(name)}
                    onChange={e => patch({ excludedActivities: e.target.checked
                      ? options.excludedActivities.filter(value => value !== name)
                      : [...options.excludedActivities, name] })}
                  />
                  {name} ({formatCount(count)})
                </label>
                {activities.length > 1 && (
                  <button type="button" aria-label={`Only ${name}`}
                    onClick={() => patch({ excludedActivities: activities.map(([type]) => type).filter(type => type !== name) })}>
                    Only
                  </button>
                )}
              </div>
            ))}
            {!included.length && <span role="status">Select at least one activity type.</span>}
          </fieldset>
        )}

        <fieldset>
          <legend>Renderer</legend>
          <div className="segmented">
            <button
              type="button"
              className={options.algorithm === 'heatmap' ? 'on' : ''}
              onClick={() => patch({ algorithm: 'heatmap' })}
            >
              Heatmap
            </button>
            <button
              type="button"
              className={options.algorithm === 'commonPaths' ? 'on' : ''}
              onClick={() => patch({ algorithm: 'commonPaths' })}
            >
              Common paths
            </button>
          </div>
          <p className="hint">
            {options.algorithm === 'heatmap'
              ? 'Color tracks by the density of GPS points.'
              : 'Combine repeated routes into lines weighted by visit count.'}
          </p>
        </fieldset>

        <PrintControls print={options.print} onChange={print => patch({ print })}>
          <BackgroundField
            value={options.background}
            onChange={(background) => patch({ background })}
          />
        </PrintControls>

        <fieldset>
          <legend>Frame</legend>
          <label className="field">
            <span>Region</span>
            <select
              value={regionValue}
              onChange={(e) => {
                const v = e.target.value
                if (v === 'auto') {
                  patch({ region: { type: 'auto', paddingFrac: 0.08 } })
                } else if (v === 'custom') {
                  patch({ region: { type: 'custom', ...customRegion } })
                } else if (v === 'view') {
                  /* keep current drag-crop */
                } else {
                  patch({ region: { type: 'named', name: v } })
                }
              }}
            >
              <option value="auto">Auto-fit data</option>
              {NAMED_REGIONS.map((name) => (
                <option key={name} value={name}>
                  {name}
                </option>
              ))}
              <option value="custom">Custom box</option>
              {options.region.type === 'view' && (
                <option value="view">Current view</option>
              )}
            </select>
          </label>
          {options.region.type === 'custom' && (
            <div className="custom-box">
              <div className="grid2">
                <NumberField
                  label="UL lat"
                  value={options.region.ulLat}
                  step={0.001}
                  onChange={(ulLat) =>
                    patch({ region: { type: 'custom', ...customRegion, ulLat } })
                  }
                />
                <NumberField
                  label="UL lon"
                  value={options.region.ulLon}
                  step={0.001}
                  onChange={(ulLon) =>
                    patch({ region: { type: 'custom', ...customRegion, ulLon } })
                  }
                />
              </div>
              <NumberField
                label="Miles"
                value={options.region.miles}
                step={1}
                min={0.5}
                onChange={(miles) =>
                  patch({ region: { type: 'custom', ...customRegion, miles } })
                }
              />
            </div>
          )}
          {options.region.type === 'view' && (
            <>
              <button
                type="button"
                className="view-copy-btn"
                title="Copy coordinates"
                aria-label="Copy coordinates"
                onClick={() => {
                  if (options.region.type !== 'view') return
                  const { ulLat, ulLon, brLat, brLon } = options.region
                  void navigator.clipboard.writeText(
                    `${ulLat}, ${ulLon}, ${brLat}, ${brLon}`,
                  )
                }}
              >
                <svg
                  width="14"
                  height="14"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  aria-hidden="true"
                >
                  <rect x="9" y="9" width="13" height="13" rx="2" />
                  <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
                </svg>
                Copy bounds
              </button>
              <p className="hint">Pick Auto or a named region to reset.</p>
            </>
          )}
          <label className="field">
            <span>Size</span>
            <select
              value={options.width}
              onChange={(e) => {
                const n = Number(e.target.value)
                patch({ width: n, height: n })
              }}
            >
              <option value={1024}>1024²</option>
              <option value={2048}>2048²</option>
              <option value={4096}>4096²</option>
            </select>
          </label>
          <div className="field">
            <span>Crop</span>
            <div className="segmented">
              <button
                type="button"
                className={options.crop === 'square' ? 'on' : ''}
                onClick={() => patch({ crop: 'square' })}
              >
                Square
              </button>
              <button
                type="button"
                className={options.crop === 'hexagon' ? 'on' : ''}
                onClick={() => patch({ crop: 'hexagon' })}
              >
                Hexagon
              </button>
            </div>
          </div>
          <GradientEditor
            value={options.gradient}
            onChange={(gradient) => patch({ gradient })}
          />
          <div className="checks">
            <label>
              <input
                type="checkbox"
                checked={options.includeFit}
                onChange={(e) => patch({ includeFit: e.target.checked })}
              />
              Include FIT
            </label>
            <label>
              <input
                type="checkbox"
                checked={options.includeGpx}
                onChange={(e) => patch({ includeGpx: e.target.checked })}
              />
              Include GPX / Samsung
            </label>
          </div>
        </fieldset>

        {options.algorithm === 'heatmap' ? (
          <fieldset>
            <legend>Heatmap</legend>
            <NumberField
              label="Gaussian σ"
              value={options.sigma}
              min={0.4}
              max={8}
              step={0.1}
              onChange={(sigma) => patch({ sigma })}
            />
            <NumberField
              label="Intensity scale"
              value={options.intensityScale}
              min={0.5}
              max={50}
              step={0.5}
              onChange={(intensityScale) => patch({ intensityScale })}
            />
          </fieldset>
        ) : (
          <fieldset>
            <legend>Common paths</legend>
            <NumberField
              label="Match radius (m)"
              value={options.matchRadius}
              min={5}
              max={200}
              step={1}
              onChange={(matchRadius) => patch({ matchRadius })}
            />
            <NumberField
              label="Merge radius (m)"
              value={options.mergeRadius}
              min={0}
              max={200}
              step={1}
              onChange={(mergeRadius) => patch({ mergeRadius })}
            />
            <p className="hint">
              Collapses duplicate strands within this distance — parallel centerlines
              and out-and-backs that doubled back on themselves. 0 disables.
            </p>
            <NumberField
              label="Min tracks"
              value={options.minTracks}
              min={1}
              max={50}
              step={1}
              onChange={(minTracks) => patch({ minTracks })}
            />
            <NumberField
              label="Min width"
              value={options.minLineWidth}
              min={0.5}
              max={32}
              step={0.5}
              onChange={(minLineWidth) =>
                patch({
                  minLineWidth,
                  maxLineWidth: Math.max(minLineWidth, options.maxLineWidth),
                })
              }
            />
            <NumberField
              label="Max width"
              value={options.maxLineWidth}
              min={0.5}
              max={32}
              step={0.5}
              onChange={(maxLineWidth) =>
                patch({
                  maxLineWidth,
                  minLineWidth: Math.min(options.minLineWidth, maxLineWidth),
                })
              }
            />
            <NumberField
              label="Full width at"
              value={options.maxWidthAt}
              min={0}
              max={10000}
              step={1}
              onChange={(maxWidthAt) => patch({ maxWidthAt })}
            />
            <p className="hint">
              Visits where the stroke hits max width. 0 uses the busiest segment.
            </p>
            <div className="checks">
              <label>
                <input
                  type="checkbox"
                  checked={options.antialias}
                  onChange={(e) => patch({ antialias: e.target.checked })}
                />
                Anti-alias
              </label>
            </div>
            <p className="hint">
              Softens stroke edges so thin diagonals stay continuous instead of
              looking dotted.
            </p>
            <details>
              <summary>Advanced</summary>
              <NumberField
                label="Sample spacing (m)"
                value={options.sampleSpacingM}
                min={5}
                max={100}
                step={1}
                onChange={(sampleSpacingM) => patch({ sampleSpacingM })}
              />
              <NumberField
                label="Min heading cos"
                value={options.minHeadingCos}
                min={0}
                max={1}
                step={0.05}
                onChange={(minHeadingCos) => patch({ minHeadingCos })}
              />
              <NumberField
                label="Min merge coverage"
                value={options.minMergeCoverage}
                min={0.1}
                max={1}
                step={0.05}
                onChange={(minMergeCoverage) => patch({ minMergeCoverage })}
              />
              <p className="hint">
                Fraction of the shorter path that must overlap the longer before the
                two are fused whole.
              </p>
              <NumberField
                label="Weld self gap (m)"
                value={options.weldSelfGapM}
                min={0}
                max={2000}
                step={10}
                onChange={(weldSelfGapM) => patch({ weldSelfGapM })}
              />
              <p className="hint">
                How far apart along a path two points must be before they can weld
                together. Raise it to protect tight switchbacks. 0 is automatic.
              </p>
              <NumberField
                label="Min stretch"
                value={options.minStretch}
                min={1}
                max={20}
                step={1}
                onChange={(minStretch) => patch({ minStretch })}
              />
              <p className="hint">
                Shortest run of samples worth keeping as its own path. Higher values
                fold more short pieces into their neighbours; above about 8 that
                starts to bend roads toward what it swallowed.
              </p>
              <NumberField
                label="Min length (m)"
                value={options.minLengthM}
                min={0}
                max={2000}
                step={10}
                onChange={(minLengthM) => patch({ minLengthM })}
              />
              <NumberField
                label="Min mean weight"
                value={options.minMeanWeight}
                min={1}
                max={20}
                step={0.5}
                onChange={(minMeanWeight) => patch({ minMeanWeight })}
              />
            </details>
          </fieldset>
        )}

        <fieldset>
          <legend>Export</legend>
          {options.print.style !== 'solid' && (
            <AttributionOption
              checked={options.print.exportAttribution}
              onChange={exportAttribution => patch({ print: { ...options.print, exportAttribution } })}
            />
          )}
          <label className="field">
            <span>Name</span>
            <input
              type="text"
              value={exportName}
              onChange={(e) => setExportName(e.target.value)}
              placeholder="export-name"
            />
          </label>
          <p className="hint">
            Folder and file base name for save. Writes{' '}
            <code>{sanitizeExportName(exportName) || 'export'}/</code> with PNG, TIFF, and
            settings.json. Load picks a settings.json file.
          </p>
        </fieldset>

        <div className="actions">
          <button
            type="button"
            className="primary"
            disabled={!stats || !included.length || busy || scrolling}
            onClick={onRender}
          >
            {busy ? 'Working…' : 'Render'}
          </button>
          <button
            type="button"
            disabled={!previewUrl || busy || scrolling || movingArt || readyKey !== optionsKey}
            onClick={() => void onSave()}
          >
            Save
          </button>
          <button type="button" disabled={busy} onClick={() => void onLoad()}>
            Load
          </button>
          <button
            type="button"
            className="span-all"
            disabled={!viewBounds || busy || scrolling}
            onClick={onZoomOut}
          >
            Zoom out {ZOOM_OUT_FACTOR}×
          </button>
        </div>
      </aside>

      <main className="stage">
        {previewUrl ? (
          <div
            ref={frameRef}
            className={`frame ${options.crop === 'hexagon' ? 'hexagon' : ''} ${busy ? '' : 'croppable'} ${shiftDown || panOffset ? 'pannable' : ''} ${panOffset ? 'panning' : ''}`}
            onPointerDown={onCropPointerDown}
            onPointerMove={onCropPointerMove}
            onPointerUp={onCropPointerUp}
            onPointerCancel={e => endDrag(e.pointerId)}
            onLostPointerCapture={e => endDrag(e.pointerId)}
          >
            <img
              src={previewUrl}
              alt="Rendered activity map"
              aria-describedby="map-controls"
              draggable={false}
              style={
                panOffset
                  ? { transform: `translate(${panOffset.x}px, ${panOffset.y}px)` }
                  : undefined
              }
            />
            {viewBounds && (
              <ArtworkLayer
                options={options}
                view={viewBounds}
                mileage={mileage}
                disabled={scrolling || (busy && zoomPending.current) || !!marquee || !!panOffset}
                onDragging={setMovingArt}
                onMove={(id, position) => {
                  const print = options.print
                  patch({ print: { ...print, positions: { ...print.positions, [id]: position } } })
                }}
              />
            )}
            {marquee && marquee.size > 2 && (
              <div
                className="marquee"
                style={{
                  left: marquee.x,
                  top: marquee.y,
                  width: marquee.size,
                  height: marquee.size,
                }}
              />
            )}
          </div>
        ) : (
          <div className="placeholder">
            <p>No map yet</p>
            <p>
              {stats
                ? 'Hit Render once. After that, option changes update the map automatically.'
                : 'Drop one or more activity zips into the sidebar to start your print.'}
            </p>
          </div>
        )}
        {previewUrl && (
          <div className="zoom-buttons" role="group" aria-label="Map zoom">
            <button type="button" aria-label="Zoom in" title="Zoom in 10%"
              disabled={!!marquee || !!panOffset || movingArt} onClick={() => zoomBy(ZOOM_STEP)}>+</button>
            <button type="button" aria-label="Zoom out" title="Zoom out one step"
              disabled={!!marquee || !!panOffset || movingArt} onClick={() => zoomBy(1 / ZOOM_STEP)}>−</button>
          </div>
        )}
        {error && <p className="stage-error" role="alert">{error}</p>}
        {(renderNote || previewUrl) && (
          <div className="stage-footer">
            {renderNote && (
              <div className="caption">
                {renderNote}
                {options.print.style !== 'solid' && !options.print.exportAttribution && (
                  <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">
                    © OpenStreetMap contributors
                  </a>
                )}
              </div>
            )}
            {previewUrl && (
              <div className="map-controls" id="map-controls">
                {marquee || panOffset || movingArt ? (
                  <p>Press <kbd>Esc</kbd> to cancel</p>
                ) : (
                  <>
                    <p>Scroll or draw a box to zoom</p>
                    <p>Hold <kbd>Shift</kbd> to pan</p>
                  </>
                )}
              </div>
            )}
          </div>
        )}
      </main>
    </div>
  )
}

const warningKey = 'heatmap-studio:hide-attribution-warning'

function AttributionOption({ checked, onChange }: {
  checked: boolean
  onChange: (checked: boolean) => void
}) {
  const [visible, setVisible] = useState(false)
  const [paused, setPaused] = useState(false)
  const [muted, setMuted] = useState(() => {
    try {
      return localStorage.getItem(warningKey) === 'true'
    } catch {
      return false
    }
  })

  useEffect(() => {
    if (!visible || paused) return
    const timer = window.setTimeout(() => setVisible(false), 6000)
    return () => window.clearTimeout(timer)
  }, [visible, paused])

  function muteWarning() {
    setVisible(false)
    setMuted(true)
    try {
      localStorage.setItem(warningKey, 'true')
    } catch {
      // Keep the preference in memory when storage is unavailable.
    }
  }

  return (
    <div className="checks">
      <label>
        <input
          type="checkbox"
          checked={checked}
          onChange={e => {
            const include = e.target.checked
            onChange(include)
            setPaused(false)
            setVisible(!include && !muted)
          }}
        />
        Include OpenStreetMap attribution in export
      </label>
      {visible && !checked && (
        <div
          className="attribution-warning"
          onMouseEnter={() => setPaused(true)}
          onMouseLeave={() => setPaused(false)}
          onFocus={() => setPaused(true)}
          onBlur={() => setPaused(false)}
        >
          <p role="alert">Attribution is off for this export. Credit OpenStreetMap if you share, display publicly, or sell the map.</p>
          <button type="button" className="view-copy-btn" onClick={muteWarning}>Do not show again</button>
        </div>
      )}
    </div>
  )
}

function BackgroundField({
  value,
  onChange,
}: {
  value: string
  onChange: (color: string) => void
}) {
  const hex = normalizeHex(value) ?? '#000000'
  const [draft, setDraft] = useState(hex)

  useEffect(() => {
    setDraft(hex)
  }, [hex])

  return (
    <div className="field">
      <div className="bg-picker">
        <label className="grad-color" title="Background color">
          <input type="color" value={hex} onChange={(e) => onChange(e.target.value)} />
        </label>
        <input
          className="bg-hex"
          spellCheck={false}
          aria-label="Background hex color"
          value={draft}
          onChange={(e) => {
            setDraft(e.target.value)
            const next = normalizeHex(e.target.value)
            if (next) onChange(next)
          }}
          onBlur={() => setDraft(hex)}
        />
        {BACKGROUND_PRESETS.map((bg) => (
          <button
            key={bg.color}
            type="button"
            className={`bg-chip ${hex === bg.color ? 'on' : ''}`}
            onClick={() => onChange(bg.color)}
          >
            {bg.label}
          </button>
        ))}
      </div>
    </div>
  )
}
