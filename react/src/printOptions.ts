export const palettes = {
  mist: { name: 'Mist', paper: '#fafaf8', park: '#e2ecdf', water: '#b1c6cb', road: '#c3c7c8', major: '#a6adaf', block: '#e5e5e1', ink: '#252825', accent: '#ac452b' },
  atlas: { name: 'Atlas', paper: '#f5ebd5', park: '#b8ca9d', water: '#75b2bb', road: '#bdab8e', major: '#a77651', block: '#dfceb0', ink: '#3b3429', accent: '#b34026' },
  tide: { name: 'Tide', paper: '#103546', park: '#195761', water: '#071d2f', road: '#578698', major: '#92b7be', block: '#214b60', ink: '#fff6de', accent: '#f2ae62' },
  night: { name: 'Carbon', paper: '#17191e', park: '#29312f', water: '#080d11', road: '#53575e', major: '#7e8588', block: '#303238', ink: '#f1eee3', accent: '#ef875d' },
}

export type MapStyle = keyof typeof palettes
export const corners = {
  nw: 'Top left', ne: 'Top right', sw: 'Bottom left', se: 'Bottom right',
}
export type Corner = keyof typeof corners
export const roses = { none: 'None', mariner: 'Mariner', survey: 'Survey' }
export const MIN_TEXT_SIZE = 10

// Center coordinates in the same 1000-unit space used for drawing the print.
export interface Position {
  x: number
  y: number
}

export interface TextLabel {
  id: string
  text: string
  size: number
}

export type ItemId = 'title' | 'subtitle' | 'mileage' | 'rose' | `label-${string}`
export type Positions = Partial<Record<ItemId, Position>>

export interface PrintOptions {
  style: 'solid' | MapStyle
  exportAttribution: boolean
  strength: number
  title: string
  subtitle: string
  showMileage: boolean
  positions: Positions
  labels: TextLabel[]
  font: 'serif' | 'sans'
  textSize: number
  textCorner: Corner
  rose: keyof typeof roses
  roseCorner: Corner
  roseSize: number
  inscription: string
  coordinates: boolean
}

export const defaultPrint: PrintOptions = {
  exportAttribution: true,
  style: 'solid', strength: 65, title: '', subtitle: '', font: 'serif',
  showMileage: false, textSize: 100, textCorner: 'ne', rose: 'none', roseCorner: 'sw',
  positions: {}, labels: [],
  roseSize: 100, inscription: '', coordinates: true,
}

export function readPrint(value: unknown): PrintOptions {
  if (!value || typeof value !== 'object') return { ...defaultPrint }
  const data = value as Record<string, unknown>
  function choice<T extends string>(key: keyof PrintOptions, choices: Record<string, unknown>, fallback: T): T {
    const item = data[key]
    return typeof item === 'string' && Object.hasOwn(choices, item) ? item as T : fallback
  }
  function range(key: 'strength' | 'textSize' | 'roseSize', min: number, max: number) {
    const n = data[key]
    return typeof n === 'number' && Number.isFinite(n)
      ? Math.min(max, Math.max(min, n)) : defaultPrint[key]
  }
  function line(item: unknown, length: number) {
    return typeof item === 'string' ? item.slice(0, length) : ''
  }
  const labels: TextLabel[] = []
  if (Array.isArray(data.labels)) {
    for (const item of data.labels) {
      if (!item || typeof item.id !== 'string' || labels.some(l => l.id === item.id)) continue
      labels.push({
        id: item.id,
        text: line(item.text, 100),
        size: Number.isFinite(item.size) ? Math.min(200, Math.max(MIN_TEXT_SIZE, item.size)) : 100,
      })
    }
  }
  const positions: Positions = {}
  const ids: ItemId[] = ['title', 'subtitle', 'mileage', 'rose']
  for (const label of labels) ids.push(`label-${label.id}`)
  if (data.positions && typeof data.positions === 'object') {
    for (const id of ids) {
      const point = (data.positions as Positions)[id]
      if (point && Number.isFinite(point.x) && Number.isFinite(point.y)) {
        positions[id] = { x: point.x, y: point.y }
      }
    }
  }
  return {
    labels,
    positions,
    style: choice<PrintOptions['style']>('style', palettes, 'solid'),
    exportAttribution: data.exportAttribution !== false,
    strength: range('strength', 10, 100),
    title: line(data.title, 60),
    subtitle: line(data.subtitle, 80),
    showMileage: data.showMileage === true,
    font: data.font === 'sans' ? 'sans' : 'serif',
    textSize: range('textSize', MIN_TEXT_SIZE, 150),
    textCorner: choice<Corner>('textCorner', corners, 'ne'),
    rose: choice<PrintOptions['rose']>('rose', roses, 'none'),
    roseCorner: choice<Corner>('roseCorner', corners, 'sw'),
    roseSize: range('roseSize', 70, 140),
    inscription: line(data.inscription, 32),
    coordinates: data.coordinates !== false,
  }
}
