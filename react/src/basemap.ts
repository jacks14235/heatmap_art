import { VectorTile } from '@mapbox/vector-tile'
import { PbfReader } from 'pbf'
import type { ViewBounds } from './options'
import { palettes, type MapStyle } from './printOptions'

const source = import.meta.env.VITE_TILE_URL || 'https://vector.openstreetmap.org/shortbread_v1'
const parks = new Set(['park', 'forest', 'wood', 'meadow', 'grass', 'grassland', 'scrub',
  'recreation_ground', 'garden', 'nature_reserve', 'golf_course', 'cemetery', 'heath'])
const highways = new Set(['motorway', 'trunk', 'primary', 'secondary', 'tertiary'])
const lanes = new Set(['service', 'track', 'footway', 'cycleway', 'path', 'steps'])

function tileY(lat: number) {
  const radians = Math.max(-85.05112878, Math.min(85.05112878, lat)) * Math.PI / 180
  return (1 - Math.asinh(Math.tan(radians)) / Math.PI) / 2
}

async function fetchTile(z: number, x: number, y: number, signal: AbortSignal) {
  const n = 2 ** z
  const column = ((x % n) + n) % n
  const response = await fetch(`${source}/${z}/${column}/${y}.mvt`, { signal })
  if (!response.ok) throw new Error(`Tile request failed (${response.status})`)
  return new VectorTile(new PbfReader(await response.arrayBuffer()))
}

export async function drawMap(width: number, height: number, bounds: ViewBounds, style: MapStyle) {
  const palette = palettes[style]
  const canvas = new OffscreenCanvas(width, height)
  const ctx = canvas.getContext('2d')!
  ctx.fillStyle = palette.paper
  ctx.fillRect(0, 0, width, height)
  const lonSpan = bounds.brLon - bounds.ulLon
  const latSpan = bounds.ulLat - bounds.brLat
  const north = tileY(bounds.ulLat)
  const south = tileY(bounds.brLat)
  if (!(lonSpan > 0 && lonSpan <= 360 && south > north)) {
    throw new Error('This view is outside the map. Zoom in or select a solid background.')
  }
  // Limit requests to the visible area. Vector geometry scales to any print size.
  const span = Math.max(lonSpan / 360, south - north)
  const z = Math.max(0, Math.min(14, Math.floor(Math.log2(4 / span))))
  const n = 2 ** z
  const left = (bounds.ulLon + 180) / 360 * n
  const columns = lonSpan / 360 * n
  const xPixel = (x: number) => (x - left) * width / columns
  // Rust uses linear latitude, so invert Mercator at every vertex, even for large views.
  function yPixel(y: number) {
    const lat = Math.atan(Math.sinh(Math.PI * (1 - 2 * y / n))) * 180 / Math.PI
    return (bounds.ulLat - lat) * height / latSpan
  }

  function drawTile(tile: VectorTile, x: number, y: number) {
    ctx.save()
    ctx.beginPath()
    const x0 = Math.round(xPixel(x))
    const y0 = Math.round(yPixel(y))
    ctx.rect(x0, y0, Math.round(xPixel(x + 1)) - x0, Math.round(yPixel(y + 1)) - y0)
    ctx.clip()
    ctx.lineJoin = 'round'
    ctx.lineCap = 'round'
    for (const layerName of ['land', 'ocean', 'water_polygons', 'water_lines', 'buildings', 'streets']) {
      const layer = tile.layers[layerName]
      if (!layer) continue
      for (let i = 0; i < layer.length; i++) {
        const feature = layer.feature(i)
        const kind = String(feature.properties.kind)
        if (layerName === 'land' && !parks.has(kind)) continue
        const road = layerName === 'streets'
        const major = road && highways.has(kind)
        ctx.beginPath()
        for (const ring of feature.loadGeometry()) {
          for (let j = 0; j < ring.length; j++) {
            const px = xPixel(x + ring[j].x / layer.extent)
            const py = yPixel(y + ring[j].y / layer.extent)
            if (j === 0) ctx.moveTo(px, py)
            else ctx.lineTo(px, py)
          }
          if (feature.type === 3) ctx.closePath()
        }
        if (feature.type === 3) {
          ctx.fillStyle = layerName === 'land' ? palette.park
            : layerName === 'buildings' ? palette.block : palette.water
          ctx.fill('evenodd')
        } else {
          ctx.strokeStyle = road ? (major ? palette.major : palette.road) : palette.water
          const weight = major ? 2.1 : lanes.has(kind) ? 0.55 : 1
          ctx.lineWidth = weight * width / 1000
          ctx.stroke()
        }
      }
    }
    ctx.restore()
  }

  const queue: [number, number][] = []
  for (let y = Math.max(0, Math.floor(north * n)); y < Math.min(n, south * n); y++) {
    for (let x = Math.floor(left); x < left + columns; x++) queue.push([x, y])
  }
  const controller = new AbortController()
  const timeout = setTimeout(() => controller.abort(), 20000)
  async function drawNext() {
    while (queue.length) {
      const [x, y] = queue.shift()!
      drawTile(await fetchTile(z, x, y, controller.signal), x, y)
    }
  }
  try {
    await Promise.all(Array.from({ length: 4 }, drawNext))
  } catch {
    controller.abort()
    throw new Error('Could not load OpenStreetMap. Retry Render or choose a solid background.')
  } finally {
    clearTimeout(timeout)
  }
  return canvas
}
