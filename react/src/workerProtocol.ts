import type { LoadStats, RenderOptions } from './options'

export type WorkerRequest =
  | { type: 'load'; zips: ArrayBuffer[]; names: string[] }
  | { type: 'stats'; excludedZips: string[] }
  | { type: 'render'; options: RenderOptions }
  | { type: 'drop' }

export type WorkerResponse =
  | { type: 'progress'; message: string }
  | { type: 'loaded'; stats: LoadStats }
  | { type: 'stats'; stats: LoadStats }
  | {
      type: 'rendered'
      preview?: Blob
      mileage: string
      png: ArrayBuffer
      tiff: ArrayBuffer
      message: string
      pathCount: number
      pointCount: number
      maxVisits: number
      view: { ulLat: number; ulLon: number; brLat: number; brLon: number }
    }
  | { type: 'error'; message: string }
