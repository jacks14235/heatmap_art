import { render_loaded, print_tiff } from './wasm/fitcoords.js'
import { drawArtwork } from './artwork'
import { palettes } from './printOptions'
import { drawMap } from './basemap'
import type { RenderOptions } from './options'

function renderTracks(key: string, progress: (message: string) => void) {
  const result = render_loaded(key, progress)
  try {
    const mileage = result.miles.toLocaleString('en-US', {
      minimumFractionDigits: 2, maximumFractionDigits: 2,
    }) + ' mi'
    return {
      png: result.png.buffer as ArrayBuffer,
      tiff: result.tiff.buffer as ArrayBuffer,
      mileage,
      message: `${mileage} in view · ${result.message}`,
      pathCount: result.path_count,
      pointCount: result.point_count,
      maxVisits: result.max_visits,
      view: {
        ulLat: result.ul_lat, ulLon: result.ul_lon,
        brLat: result.br_lat, brLon: result.br_lon,
      },
    }
  } finally {
    result.free()
  }
}

let tracksCache: { key: string; data: ReturnType<typeof renderTracks> } | undefined
let mapCache: { key: string; canvas: OffscreenCanvas } | undefined

export function clearLayers() {
  tracksCache = undefined
  mapCache = undefined
}

export async function compose(options: RenderOptions, progress: (message: string) => void) {
  const { print, ...tracks } = options
  const mapped = print.style !== 'solid'
  const artwork = Boolean(print.title || print.subtitle || print.showMileage ||
    print.rose !== 'none' || print.labels.length)
  const mode = mapped ? 'transparentLayer' : artwork ? 'solidLayer' : 'print'
  const key = JSON.stringify({ ...tracks, output: mode })
  if (tracksCache?.key !== key) {
    tracksCache = { key, data: renderTracks(key, progress) }
  }
  const { png, tiff, ...info } = tracksCache.data
  if (mode === 'print') {
    tracksCache = undefined
    return { ...info, png, tiff }
  }

  const image = await createImageBitmap(new Blob([png], { type: 'image/png' }))
  const { width, height } = image
  const canvas = new OffscreenCanvas(width, height)
  const ctx = canvas.getContext('2d', { willReadFrequently: true })!
  try {
    if (options.crop === 'hexagon') {
      const d = width * Math.sqrt(3) / 4
      ctx.beginPath()
      ctx.moveTo(width / 2, 0)
      ctx.lineTo(width / 2 + d, height / 4)
      ctx.lineTo(width / 2 + d, 3 * height / 4)
      ctx.lineTo(width / 2, height)
      ctx.lineTo(width / 2 - d, 3 * height / 4)
      ctx.lineTo(width / 2 - d, height / 4)
      ctx.closePath()
      ctx.clip()
    }
    if (print.style !== 'solid') {
      const mapKey = JSON.stringify([width, height, info.view, print.style])
      if (mapCache?.key !== mapKey) {
        progress('Drawing OpenStreetMap…')
        const map = await drawMap(width, height, info.view, print.style)
        mapCache = { key: mapKey, canvas: map }
      }
      ctx.fillStyle = palettes[print.style].paper
      ctx.fillRect(0, 0, width, height)
      ctx.globalAlpha = print.strength / 100
      ctx.drawImage(mapCache.canvas, 0, 0)
      ctx.globalAlpha = 1
    }
    ctx.drawImage(image, 0, 0)
  } finally {
    image.close()
  }
  // Keep the editable overlay separate from the map in the interactive preview.
  const preview = mapped ? await canvas.convertToBlob() : new Blob([png], { type: 'image/png' })
  drawArtwork(ctx, options, info.view, info.mileage)
  const pixels = ctx.getImageData(0, 0, width, height)
  const output = await canvas.convertToBlob({ type: 'image/png' })
  return {
    ...info,
    preview,
    png: await output.arrayBuffer(),
    tiff: print_tiff(new Uint8Array(pixels.data.buffer), width, height).buffer as ArrayBuffer,
  }
}
