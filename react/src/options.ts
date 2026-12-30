import { defaultPrint, readPrint, type PrintOptions } from './printOptions'
import { DEFAULT_BACKGROUND, normalizeHex } from './backgrounds'

export type Algorithm = 'heatmap' | 'commonPaths'

export type RegionSpec =
  | { type: 'named'; name: string }
  | { type: 'custom'; ulLat: number; ulLon: number; miles: number }
  | { type: 'auto'; paddingFrac: number }
  | { type: 'view'; ulLat: number; ulLon: number; brLat: number; brLon: number }

export interface ViewBounds {
  ulLat: number
  ulLon: number
  brLat: number
  brLon: number
}

export const ZOOM_OUT_FACTOR = 3

export function expandView(b: ViewBounds, factor = ZOOM_OUT_FACTOR): RegionSpec {
  const latSpan = b.ulLat - b.brLat
  const lonSpan = b.brLon - b.ulLon
  const cy = (b.ulLat + b.brLat) / 2
  const cx = (b.ulLon + b.brLon) / 2
  return {
    type: 'view',
    ulLat: cy + (latSpan * factor) / 2,
    brLat: cy - (latSpan * factor) / 2,
    ulLon: cx - (lonSpan * factor) / 2,
    brLon: cx + (lonSpan * factor) / 2,
  }
}

export function panView(b: ViewBounds, dxFrac: number, dyFrac: number): RegionSpec {
  const latSpan = b.ulLat - b.brLat
  const lonSpan = b.brLon - b.ulLon
  const dLat = dyFrac * latSpan
  const dLon = -dxFrac * lonSpan
  return {
    type: 'view',
    ulLat: b.ulLat + dLat,
    brLat: b.brLat + dLat,
    ulLon: b.ulLon + dLon,
    brLon: b.brLon + dLon,
  }
}

export function viewFromFracs(
  b: ViewBounds,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): RegionSpec {
  const lat = (fy: number) => b.ulLat - fy * (b.ulLat - b.brLat)
  const lon = (fx: number) => b.ulLon + fx * (b.brLon - b.ulLon)
  const left = Math.min(x0, x1)
  const right = Math.max(x0, x1)
  const top = Math.min(y0, y1)
  const bottom = Math.max(y0, y1)
  return {
    type: 'view',
    ulLat: lat(top),
    ulLon: lon(left),
    brLat: lat(bottom),
    brLon: lon(right),
  }
}

export const NAMED_REGIONS = [
  'princeton',
  'boulder',
  'boulder2',
  'duke',
  'mendham',
  'mendham2',
  'parkcity',
  'us',
] as const

/** UL lat/lon + side length in miles — mirrors `rust/src/geo.rs`. */
export const NAMED_REGION_COORDS: Record<
  (typeof NAMED_REGIONS)[number],
  { ulLat: number; ulLon: number; miles: number }
> = {
  princeton: { ulLat: 40.430217, ulLon: -74.767882, miles: 12 },
  boulder: { ulLat: 40.111741, ulLon: -105.365283, miles: 20 },
  boulder2: { ulLat: 40.167741, ulLon: -105.650283, miles: 30 },
  duke: { ulLat: 36.031007, ulLon: -79.014064, miles: 7 },
  mendham: { ulLat: 40.896692, ulLon: -74.845338, miles: 25 },
  mendham2: { ulLat: 40.886692, ulLon: -74.715338, miles: 15 },
  parkcity: { ulLat: 40.748435, ulLon: -111.57005, miles: 10 },
  us: { ulLat: 49.921607, ulLon: -126.647587, miles: 3000 },
}

export const GRADIENTS = [
  'temp',
  'heat',
  'heat2',
  'cool',
  'rainbow',
  'rainbow_no_wrap',
] as const

export type GradientName = (typeof GRADIENTS)[number]

export interface GradientStop {
  t: number
  color: string
}

export type GradientSpec =
  | { type: 'preset'; name: GradientName }
  | { type: 'custom'; stops: GradientStop[] }

/** Stop lists matching `rust/src/gradient.rs` presets. */
export const PRESET_STOPS: Record<GradientName, GradientStop[]> = {
  temp: [
    { t: 0, color: '#00ffff' },
    { t: 1 / 3, color: '#00ff00' },
    { t: 2 / 3, color: '#ffff00' },
    { t: 1, color: '#ff0000' },
  ],
  heat: [
    { t: 0, color: '#ff0000' },
    { t: 1, color: '#ffff00' },
  ],
  heat2: [
    { t: 0, color: '#ff0000' },
    { t: 0.66, color: '#ff7f00' },
    { t: 1, color: '#ffff00' },
  ],
  cool: [
    { t: 0, color: '#0000ff' },
    { t: 0.5, color: '#00ffff' },
    { t: 1, color: '#00ff00' },
  ],
  rainbow: [
    { t: 0, color: '#ff0000' },
    { t: 1 / 6, color: '#ffff00' },
    { t: 2 / 6, color: '#00ff00' },
    { t: 3 / 6, color: '#00ffff' },
    { t: 4 / 6, color: '#0000ff' },
    { t: 5 / 6, color: '#ff00ff' },
    { t: 1, color: '#ff0000' },
  ],
  rainbow_no_wrap: [
    { t: 0, color: '#ff0000' },
    { t: 0.2, color: '#ffff00' },
    { t: 0.4, color: '#00ff00' },
    { t: 0.6, color: '#00ffff' },
    { t: 0.8, color: '#0000ff' },
    { t: 1, color: '#ff00ff' },
  ],
}

export function resolveGradientStops(gradient: GradientSpec): GradientStop[] {
  if (gradient.type === 'custom') return gradient.stops
  return PRESET_STOPS[gradient.name] ?? PRESET_STOPS.temp
}

export function sortedStops(stops: GradientStop[]): GradientStop[] {
  return [...stops].sort((a, b) => a.t - b.t)
}

export function stopsToCss(stops: GradientStop[], direction = '90deg'): string {
  const parts = sortedStops(stops).map((s) => `${s.color} ${(s.t * 100).toFixed(2)}%`)
  return `linear-gradient(${direction}, ${parts.join(', ')})`
}

function parseHex(color: string): [number, number, number] {
  const h = color.trim().replace('#', '')
  const full = h.length === 3 ? [...h].map((c) => c + c).join('') : h
  return [
    Number.parseInt(full.slice(0, 2), 16) || 0,
    Number.parseInt(full.slice(2, 4), 16) || 0,
    Number.parseInt(full.slice(4, 6), 16) || 0,
  ]
}

function toHex(r: number, g: number, b: number): string {
  return `#${[r, g, b]
    .map((n) => Math.round(n).toString(16).padStart(2, '0'))
    .join('')}`
}

export function sampleGradient(stops: GradientStop[], t: number): string {
  const sorted = sortedStops(stops)
  if (sorted.length === 0) return '#ffffff'
  if (t <= sorted[0].t) return sorted[0].color
  const last = sorted[sorted.length - 1]
  if (t >= last.t) return last.color
  let i = 1
  while (i < sorted.length && sorted[i].t <= t) i += 1
  const a = sorted[i - 1]
  const b = sorted[i]
  const span = b.t - a.t
  const rat = span === 0 ? 0 : (t - a.t) / span
  const [ar, ag, ab] = parseHex(a.color)
  const [br, bg, bb] = parseHex(b.color)
  return toHex(ar + (br - ar) * rat, ag + (bg - ag) * rat, ab + (bb - ab) * rat)
}

export type Crop = 'square' | 'hexagon'

export interface RenderOptions {
  print: PrintOptions
  algorithm: Algorithm
  region: RegionSpec
  background: string
  gradient: GradientSpec
  width: number
  height: number
  crop: Crop
  excludedActivities: string[]
  excludedZips: string[]
  includeFit: boolean
  includeGpx: boolean
  sigma: number
  intensityScale: number
  minTracks: number
  matchRadius: number
  mergeRadius: number
  minMergeCoverage: number
  weldSelfGapM: number
  sampleSpacingM: number
  minHeadingCos: number
  minStretch: number
  minLengthM: number
  minMeanWeight: number
  minLineWidth: number
  maxLineWidth: number
  maxWidthAt: number
  antialias: boolean
}

export const DEFAULT_OPTIONS: RenderOptions = {
  print: defaultPrint,
  algorithm: 'heatmap',
  region: { type: 'auto', paddingFrac: 0.08 },
  background: DEFAULT_BACKGROUND,
  gradient: { type: 'preset', name: 'temp' },
  width: 2048,
  height: 2048,
  crop: 'square',
  excludedActivities: [],
  excludedZips: [],
  includeFit: true,
  includeGpx: true,
  sigma: 1,
  intensityScale: 10,
  minTracks: 2,
  matchRadius: 25,
  mergeRadius: 25,
  minMergeCoverage: 0.5,
  weldSelfGapM: 0,
  sampleSpacingM: 15,
  minHeadingCos: 0.5,
  minStretch: 3,
  minLengthM: 50,
  minMeanWeight: 1,
  minLineWidth: 1,
  maxLineWidth: 4,
  maxWidthAt: 0,
  antialias: true,
}

const STORAGE_KEY = 'heatmap-studio:options'

function isGradientName(value: unknown): value is GradientName {
  return typeof value === 'string' && (GRADIENTS as readonly string[]).includes(value)
}

function num(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback
}

function bool(value: unknown, fallback: boolean): boolean {
  return typeof value === 'boolean' ? value : fallback
}

function sanitizeStop(value: unknown): GradientStop | null {
  if (!value || typeof value !== 'object') return null
  const rec = value as Record<string, unknown>
  const color = typeof rec.color === 'string' ? normalizeHex(rec.color) : null
  const t = num(rec.t, NaN)
  if (!color || !Number.isFinite(t)) return null
  return { t: Math.min(1, Math.max(0, t)), color }
}

function sanitizeGradient(value: unknown): GradientSpec {
  if (!value || typeof value !== 'object') return DEFAULT_OPTIONS.gradient
  const rec = value as Record<string, unknown>
  if (rec.type === 'preset' && isGradientName(rec.name)) {
    return { type: 'preset', name: rec.name }
  }
  if (rec.type === 'custom' && Array.isArray(rec.stops)) {
    const stops = rec.stops.map(sanitizeStop).filter((s): s is GradientStop => s != null)
    if (stops.length >= 2) return { type: 'custom', stops }
  }
  return DEFAULT_OPTIONS.gradient
}

function sanitizeRegion(value: unknown): RegionSpec {
  if (!value || typeof value !== 'object') return DEFAULT_OPTIONS.region
  const rec = value as Record<string, unknown>
  if (rec.type === 'named' && typeof rec.name === 'string') {
    const name = rec.name.toLowerCase()
    if ((NAMED_REGIONS as readonly string[]).includes(name)) {
      return { type: 'named', name }
    }
  }
  if (rec.type === 'custom') {
    return {
      type: 'custom',
      ulLat: num(rec.ulLat, 40.430217),
      ulLon: num(rec.ulLon, -74.767882),
      miles: num(rec.miles, 12),
    }
  }
  if (rec.type === 'auto') {
    return { type: 'auto', paddingFrac: num(rec.paddingFrac, 0.08) }
  }
  if (rec.type === 'view') {
    return {
      type: 'view',
      ulLat: num(rec.ulLat, 40.43),
      ulLon: num(rec.ulLon, -74.77),
      brLat: num(rec.brLat, 40.25),
      brLon: num(rec.brLon, -74.55),
    }
  }
  return DEFAULT_OPTIONS.region
}

export function sanitizeOptions(value: unknown): RenderOptions {
  if (!value || typeof value !== 'object') return { ...DEFAULT_OPTIONS }
  const rec = value as Record<string, unknown>
  const background =
    typeof rec.background === 'string'
      ? normalizeHex(rec.background) ??
        (rec.background === 'white' ? '#ffffff' : rec.background === 'black' ? '#000000' : null)
      : null
  const width = num(rec.width, DEFAULT_OPTIONS.width)
  const height = num(rec.height, width)
  const legacyWidth = num(rec.lineWidth, NaN)
  return {
    print: readPrint(rec.print),
    algorithm: rec.algorithm === 'commonPaths' ? 'commonPaths' : 'heatmap',
    region: sanitizeRegion(rec.region),
    background: background ?? DEFAULT_OPTIONS.background,
    gradient: sanitizeGradient(rec.gradient),
    width,
    height,
    crop: rec.crop === 'hexagon' ? 'hexagon' : 'square',
    excludedActivities: Array.isArray(rec.excludedActivities)
      ? rec.excludedActivities.filter((value): value is string => typeof value === 'string')
      : [],
    excludedZips: Array.isArray(rec.excludedZips)
      ? rec.excludedZips.filter((value): value is string => typeof value === 'string')
      : [],
    includeFit: bool(rec.includeFit, DEFAULT_OPTIONS.includeFit),
    includeGpx: bool(rec.includeGpx, DEFAULT_OPTIONS.includeGpx),
    sigma: num(rec.sigma, DEFAULT_OPTIONS.sigma),
    intensityScale: num(rec.intensityScale, DEFAULT_OPTIONS.intensityScale),
    minTracks: num(rec.minTracks, DEFAULT_OPTIONS.minTracks),
    matchRadius: num(rec.matchRadius, DEFAULT_OPTIONS.matchRadius),
    mergeRadius: num(rec.mergeRadius, DEFAULT_OPTIONS.mergeRadius),
    minMergeCoverage: num(rec.minMergeCoverage, DEFAULT_OPTIONS.minMergeCoverage),
    weldSelfGapM: num(rec.weldSelfGapM, DEFAULT_OPTIONS.weldSelfGapM),
    sampleSpacingM: num(rec.sampleSpacingM, DEFAULT_OPTIONS.sampleSpacingM),
    minHeadingCos: num(rec.minHeadingCos, DEFAULT_OPTIONS.minHeadingCos),
    minStretch: num(rec.minStretch, DEFAULT_OPTIONS.minStretch),
    minLengthM: num(rec.minLengthM, DEFAULT_OPTIONS.minLengthM),
    minMeanWeight: num(rec.minMeanWeight, DEFAULT_OPTIONS.minMeanWeight),
    minLineWidth: num(
      rec.minLineWidth,
      Number.isFinite(legacyWidth) ? legacyWidth : DEFAULT_OPTIONS.minLineWidth,
    ),
    maxLineWidth: num(
      rec.maxLineWidth,
      Number.isFinite(legacyWidth) ? legacyWidth : DEFAULT_OPTIONS.maxLineWidth,
    ),
    maxWidthAt: num(rec.maxWidthAt, DEFAULT_OPTIONS.maxWidthAt),
    antialias: bool(rec.antialias, DEFAULT_OPTIONS.antialias),
  }
}

export function loadStoredOptions(): RenderOptions {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return { ...DEFAULT_OPTIONS }
    return sanitizeOptions(JSON.parse(raw))
  } catch {
    return { ...DEFAULT_OPTIONS }
  }
}

export function saveStoredOptions(options: RenderOptions) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(options))
  } catch {
    /* private mode / quota */
  }
}

/** Preserve exact view corners when round-tripping a zoomed print. */
export function regionForExport(
  region: RegionSpec,
  viewBounds?: ViewBounds | null,
): RegionSpec {
  if (region.type === 'auto' || region.type === 'custom') return region
  if (region.type === 'named') {
    const coords = NAMED_REGION_COORDS[region.name as (typeof NAMED_REGIONS)[number]]
    if (coords) return { type: 'custom', ...coords }
    return { type: 'custom', ulLat: 40.430217, ulLon: -74.767882, miles: 12 }
  }
  return { type: 'view', ...(viewBounds ?? region) }
}

export function settingsForExport(
  options: RenderOptions,
  viewBounds?: ViewBounds | null,
): RenderOptions {
  return {
    ...options,
    region: regionForExport(options.region, viewBounds),
  }
}

export function parseSettingsFile(text: string): RenderOptions {
  const raw = JSON.parse(text) as unknown
  if (raw && typeof raw === 'object' && 'options' in raw) {
    return sanitizeOptions((raw as { options: unknown }).options)
  }
  return sanitizeOptions(raw)
}

export interface LoadStats {
  activityCounts: Record<string, number>
  zipCounts: Record<string, number>
  fileCount: number
  trackCount: number
  pointCount: number
  latMin: number
  latMax: number
  lonMin: number
  lonMax: number
}
