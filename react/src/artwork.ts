import type { RenderOptions, ViewBounds } from './options'
import { palettes, type PrintOptions, type Position, type ItemId } from './printOptions'

type Context = OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D
const tau = 2 * Math.PI

function circle(ctx: Context, radius: number, stroke: string, weight: number, fill?: string) {
  ctx.beginPath()
  ctx.arc(0, 0, radius, 0, tau)
  if (fill) {
    ctx.fillStyle = fill
    ctx.fill()
  }
  ctx.lineWidth = weight
  ctx.strokeStyle = stroke
  ctx.stroke()
}

function triangle(ctx: Context, tip: number, side: number, base: number, color: string) {
  ctx.beginPath()
  ctx.moveTo(0, -tip)
  ctx.lineTo(side, -base)
  ctx.lineTo(0, 0)
  ctx.closePath()
  ctx.fillStyle = color
  ctx.fill()
  ctx.lineWidth = 0.9
  ctx.stroke()
}

function compass(ctx: Context, print: PrintOptions, ink: string, paper: string, accent: string) {
  const classic = print.rose === 'mariner'
  const words = print.inscription.trim().toUpperCase()
  ctx.save()
  circle(ctx, 98, ink, 1.5, paper)
  circle(ctx, 94, ink, 0.7)
  const rim = words ? 74 : 90
  if (words) {
    circle(ctx, 77, ink, 0.7)
    ctx.fillStyle = ink
    ctx.font = classic ? 'bold 12px Georgia, serif' : 'bold 11px Arial, sans-serif'
    const letters = Array.from(words)
    const step = Math.min(0.153, 4.4 / letters.length)
    letters.forEach((letter, i) => {
      ctx.save()
      ctx.rotate(step * (i - (letters.length - 1) / 2))
      ctx.fillText(letter, 0, -85, step * 78)
      ctx.restore()
    })
    ctx.font = '16px Georgia, serif'
    ctx.fillText('✦', 0, 85)
  }
  ctx.scale(rim / 90, rim / 90)
  ctx.fillStyle = ink
  for (let i = 0; i < 120; i++) {
    ctx.save()
    ctx.rotate(i * tau / 120)
    const major = i % 5 === 0
    ctx.fillRect(major ? -0.8 : -0.4, -90, major ? 1.6 : 0.8, major ? 7 : 3)
    ctx.restore()
  }
  circle(ctx, 60, ink, 0.8)
  circle(ctx, classic ? 48 : 33, ink, 0.7)
  ctx.font = classic ? 'bold 16px Georgia, serif' : 'bold 14px Arial, sans-serif'
  for (const [i, label] of ['N', 'E', 'S', 'W'].entries()) {
    const angle = tau * i / 4
    ctx.fillStyle = i === 0 ? accent : ink
    ctx.fillText(label, 72 * Math.sin(angle), -72 * Math.cos(angle))
  }
  if (classic) {
    for (let i = 0; i < 16; i++) {
      ctx.save()
      ctx.rotate(i * tau / 16)
      const length = i % 4 === 0 ? 59 : i % 2 === 0 ? 45 : 30
      triangle(ctx, length, -7, 17, i === 0 ? accent : ink)
      triangle(ctx, length, 7, 17, paper)
      ctx.restore()
    }
  } else {
    ctx.fillStyle = ink
    ctx.fillRect(-60, -0.75, 120, 1.5)
    ctx.fillRect(-0.75, -60, 1.5, 120)
    for (let i = 0; i < 2; i++) {
      ctx.rotate(i * Math.PI)
      triangle(ctx, 60, -13, 0, i ? ink : accent)
      triangle(ctx, 60, 13, 0, paper)
    }
  }
  circle(ctx, 8, ink, 1.5, paper)
  circle(ctx, 3, ink, 1, accent)
  ctx.restore()
}

function centerLabel(view: ViewBounds) {
  const lat = (view.ulLat + view.brLat) / 2
  const lon = (view.ulLon + view.brLon) / 2
  return `${Math.abs(lat).toFixed(4)}°${lat < 0 ? 'S' : 'N'}  ·  ${Math.abs(lon).toFixed(4)}°${lon < 0 ? 'W' : 'E'}`
}

function badge(ctx: Context, text: string, x: number, y: number, maxWidth: number, ink: string, paper: string) {
  const w = Math.min(ctx.measureText(text).width, maxWidth)
  ctx.fillStyle = paper
  ctx.fillRect(x - w / 2 - 5, y - 10, w + 10, 20)
  ctx.fillStyle = ink
  ctx.fillText(text, x, y, maxWidth)
}

export interface ArtworkBox extends Position {
  id: ItemId
  name: string
  width: number
  height: number
}

export function fitBox(box: ArtworkBox, options: RenderOptions): ArtworkBox {
  const hex = options.crop === 'hexagon'
  const halfWidth = box.width / 2
  const halfHeight = box.height / 2
  const side = (hex ? 68 : 4) + halfWidth
  const x = Math.max(side, Math.min(1000 - side, box.x))
  // A bare dial can sit tangent to a sloped edge. A caption needs its full width.
  let edge = halfHeight
  if (hex) {
    const round = box.id === 'rose' && !options.print.coordinates
    const reach = round ? 2 * halfHeight : halfWidth + Math.sqrt(3) * halfHeight
    edge = (Math.abs(x - 500) + reach) / Math.sqrt(3) + 2
  }
  const y = Math.max(edge, Math.min(1000 - edge, box.y))
  return { ...box, x, y }
}

function drawCredit(ctx: Context, boxes: ArtworkBox[], hex: boolean, ink: string, paper: string) {
  const text = '© OpenStreetMap contributors · openstreetmap.org/copyright'
  ctx.font = '14px Arial, sans-serif'
  const width = Math.min(ctx.measureText(text).width, hex ? 338 : 470)
  const halfWidth = width / 2 + 5
  // Prefer the usual bottom center, then try the perimeter before moving inward.
  for (let inset = hex ? 118 : 17; inset <= 500; inset += 22) {
    const room = hex ? Math.min(433, (inset - 10) * Math.sqrt(3)) : 500
    const left = 1000 / 2 - room + halfWidth + 6
    for (const y of [1000 - inset, inset]) {
      for (const x of [500, left, 1000 - left]) {
        const occupied = boxes.some(box =>
          Math.abs(x - box.x) < halfWidth + box.width / 2 + 4 &&
          Math.abs(y - box.y) < 14 + box.height / 2)
        if (!occupied) {
          badge(ctx, text, x, y, width, ink, paper)
          return
        }
      }
    }
  }
  badge(ctx, text, 500, hex ? 882 : 983, width, ink, paper)
}

export function drawArtwork(
  ctx: Context,
  options: RenderOptions,
  view: ViewBounds,
  mileage: string,
) {
  const { print, background, crop } = options
  const hex = crop === 'hexagon'
  const map = print.style === 'solid' ? null : palettes[print.style]
  const [r, g, b] = [1, 3, 5].map(i => parseInt(background.slice(i, i + 2), 16))
  const colors = map ?? (r * 0.299 + g * 0.587 + b * 0.114 > 140 ? palettes.mist : palettes.night)
  const { ink, accent } = colors
  const paper = map?.paper ?? background
  const boxes: ArtworkBox[] = []
  const displaced = new Set<ItemId>()
  function place(box: ArtworkBox) {
    const requested = { ...box, ...print.positions[box.id] }
    const fitted = fitBox(requested, options)
    // A sloped crop can push several previously separate labels onto one edge.
    // Only reflow items displaced by the crop, preserving deliberate overlaps.
    if (hex && (requested.y !== fitted.y || displaced.size)) {
      const direction = requested.y < 500 ? 1 : -1
      const ordered = [...boxes].sort((a, b) => direction * (a.y - b.y))
      for (const other of ordered) {
        if (requested.y === fitted.y && !displaced.has(other.id)) continue
        const gap = (fitted.height + other.height) / 2 + 6
        if (Math.abs(other.x - fitted.x) < (other.width + fitted.width) / 2 &&
            Math.abs(other.y - fitted.y) < gap) {
          fitted.y = fitBox({ ...fitted, y: other.y + direction * gap }, options).y
        }
      }
      if (requested.y !== fitted.y) displaced.add(box.id)
    }
    boxes.push(fitted)
    return fitted
  }

  ctx.save()
  ctx.scale(ctx.canvas.width / 1000, ctx.canvas.height / 1000)
  ctx.textBaseline = 'middle'
  ctx.textAlign = 'center'
  ctx.fillStyle = ink
  ctx.strokeStyle = paper
  ctx.lineJoin = 'round'
  const hasText = Boolean(print.title || print.subtitle || print.showMileage)
  const top = print.textCorner.startsWith('n')
  const left = print.textCorner.endsWith('w')
  const roseTop = print.roseCorner.startsWith('n')
  const roseLeft = print.roseCorner.endsWith('w')
  const sameRow = print.rose !== 'none' && roseTop === top
  const serif = print.font === 'serif'
  const family = serif ? 'Georgia, serif' : 'Arial, sans-serif'

  function line(id: ItemId, name: string, text: string, fontSize: number, weight: string, y: number) {
    if (!text.trim()) return
    const custom = id.startsWith('label-')
    const maxWidth = custom ? (hex ? 750 : 960) : hex ? 394 : sameRow ? 580 : 900
    ctx.font = `${weight} ${fontSize}px ${family}`
    ctx.lineWidth = Math.min(4, fontSize * 0.14)
    const width = Math.min(ctx.measureText(text).width, maxWidth)
    const margin = hex ? 303 : 48
    const anchor = margin + width / 2
    const x = custom ? 500 : left ? anchor : 1000 - anchor
    const box = place({ id, name, x, y, width: width + 8, height: fontSize * 1.1 + ctx.lineWidth })
    ctx.strokeText(text, box.x, box.y, maxWidth)
    ctx.fillText(text, box.x, box.y, maxWidth)
  }

  const size = print.textSize / 100
  const subtitleOffset = print.title && print.subtitle ? 56 * size : 0
  const mileageOffset = print.showMileage && (print.title || print.subtitle)
    ? subtitleOffset + (print.subtitle ? 42 : 54) * size : 0
  const edge = hex ? 186 : 40 + 28 * size
  const y = top ? edge : 1000 - edge - Math.max(subtitleOffset, mileageOffset)
  line('title', 'Title', print.title, 58 * size, 'bold', y)
  line('subtitle', 'Subtitle', print.subtitle, 34 * size, serif ? 'italic' : 'normal', y + subtitleOffset)
  if (print.showMileage) {
    const fontSize = print.title || print.subtitle ? 28 : 44
    line('mileage', 'Mileage', mileage, fontSize * size, 'bold', y + mileageOffset)
  }
  if (print.rose !== 'none') {
    ctx.save()
    const scale = print.roseSize / 100 * (hex ? 0.83 : 1)
    const margin = hex ? 255 : 36 + 100 * scale
    const inset = hex ? (hasText && sameRow ? 438 : 345) : 36 + 100 * scale
    const extra = print.coordinates ? 28 * scale : 0
    const box = place({
      id: 'rose', name: 'Compass rose',
      x: roseLeft ? margin : 1000 - margin,
      y: roseTop ? inset + extra / 2 : 1000 - inset - extra / 2,
      width: (print.coordinates ? 216 : 200) * scale,
      height: 200 * scale + extra,
    })
    ctx.translate(box.x, box.y - extra / 2)
    ctx.scale(scale, scale)
    compass(ctx, print, ink, paper, accent)
    if (print.coordinates) {
      ctx.font = '13px monospace'
      badge(ctx, centerLabel(view), 0, 115, 204, ink, paper)
    }
    ctx.restore()
  }
  print.labels.forEach((label, index) => {
    const baseline = 500 + (index % 2 ? 1 : -1) * Math.ceil(index / 2) * 54
    line(`label-${label.id}`, label.text, label.text, 32 * label.size / 100, 'normal', baseline)
  })
  if (map && print.exportAttribution) drawCredit(ctx, boxes, hex, ink, paper)
  ctx.restore()
  return boxes
}
