import init, { current_stats, drop_export, load_exports } from './wasm/fitcoords.js'
import { clearLayers, compose } from './compose'
import type { WorkerRequest, WorkerResponse } from './workerProtocol'

interface WorkerScope {
  onmessage: ((ev: MessageEvent<WorkerRequest>) => void) | null
  postMessage(message: WorkerResponse, transfer?: Transferable[]): void
}

const ctx = self as unknown as WorkerScope

function post(msg: WorkerResponse, transfer?: Transferable[]) {
  ctx.postMessage(msg, transfer)
}

let ready: Promise<void> | null = null

function ensureInit() {
  if (!ready) {
    ready = init().then(() => undefined)
  }
  return ready
}

function progress(message: string) {
  post({ type: 'progress', message })
}

function readStats(stats: { activity_counts: string; zip_counts: string; file_count: number; track_count: number; point_count: number; lat_min: number; lat_max: number; lon_min: number; lon_max: number; free(): void }) {
  const parsed = {
    activityCounts: JSON.parse(stats.activity_counts),
    zipCounts: JSON.parse(stats.zip_counts),
    fileCount: stats.file_count,
    trackCount: stats.track_count,
    pointCount: stats.point_count,
    latMin: stats.lat_min,
    latMax: stats.lat_max,
    lonMin: stats.lon_min,
    lonMax: stats.lon_max,
  }
  stats.free()
  return parsed
}

ctx.onmessage = async (event: MessageEvent<WorkerRequest>) => {
  try {
    await ensureInit()
    const data = event.data
    if (data.type === 'load') {
      clearLayers()
      const stats = load_exports(
        JSON.stringify(data.names),
        data.zips.map(zip => new Uint8Array(zip)),
        progress,
      )
      post({ type: 'loaded', stats: readStats(stats) })
      return
    }
    if (data.type === 'stats') {
      const stats = current_stats(JSON.stringify(data.excludedZips))
      post({ type: 'stats', stats: readStats(stats) })
      return
    }
    if (data.type === 'render') {
      const result = await compose(data.options, progress)
      post({ type: 'rendered', ...result }, [result.png, result.tiff])
      return
    }
    if (data.type === 'drop') {
      clearLayers()
      drop_export()
    }
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err)
    post({ type: 'error', message })
  }
}
