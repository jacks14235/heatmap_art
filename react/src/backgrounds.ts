export const DEFAULT_BACKGROUND = '#000000'

export const BACKGROUND_PRESETS = [
  { label: 'Black', color: '#000000' },
  { label: 'White', color: '#ffffff' },
] as const

export function normalizeHex(value: string): string | null {
  const v = value.trim()
  if (/^#[0-9a-fA-F]{6}$/.test(v)) return v.toLowerCase()
  if (/^[0-9a-fA-F]{6}$/.test(v)) return `#${v.toLowerCase()}`
  if (/^#[0-9a-fA-F]{3}$/.test(v)) {
    const h = v.slice(1).toLowerCase()
    return `#${h[0]}${h[0]}${h[1]}${h[1]}${h[2]}${h[2]}`
  }
  return null
}
