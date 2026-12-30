import { useCallback, useEffect, useId, useRef, useState, type PointerEvent } from 'react'
import {
  GRADIENTS,
  resolveGradientStops,
  sampleGradient,
  stopsToCss,
  type GradientName,
  type GradientSpec,
  type GradientStop,
} from './options'

const MIN_STOPS = 2
const MAX_STOPS = 12
const HANDLE_HIT_PX = 14

function clamp01(t: number) {
  return Math.min(1, Math.max(0, t))
}

function isGradientName(value: string): value is GradientName {
  return (GRADIENTS as readonly string[]).includes(value)
}

type Props = {
  value: GradientSpec
  onChange: (gradient: GradientSpec) => void
}

export default function GradientEditor({ value, onChange }: Props) {
  const labelId = useId()
  const trackRef = useRef<HTMLDivElement>(null)
  const dragIndex = useRef<number | null>(null)
  const didDrag = useRef(false)
  const pendingCommit = useRef(false)
  const stopsRef = useRef<GradientStop[]>(resolveGradientStops(value))
  const [stops, setStops] = useState<GradientStop[]>(() => resolveGradientStops(value))
  const [selected, setSelected] = useState(0)

  useEffect(() => {
    const next = resolveGradientStops(value).map((s) => ({ ...s }))
    const encoded = JSON.stringify(next)
    if (encoded === JSON.stringify(stopsRef.current)) return
    stopsRef.current = next
    setStops(next)
    setSelected(0)
  }, [value])

  const emit = useCallback(
    (next: GradientStop[]) => {
      stopsRef.current = next
      setStops(next)
      onChange({ type: 'custom', stops: next.map((s) => ({ t: s.t, color: s.color })) })
    },
    [onChange],
  )

  const tFromEvent = (clientX: number) => {
    const rect = trackRef.current?.getBoundingClientRect()
    if (!rect || rect.width <= 0) return 0
    return clamp01((clientX - rect.left) / rect.width)
  }

  const hitHandle = (clientX: number) => {
    const rect = trackRef.current?.getBoundingClientRect()
    if (!rect || rect.width <= 0) return null
    const t = (clientX - rect.left) / rect.width
    const threshold = HANDLE_HIT_PX / rect.width
    let best: number | null = null
    let bestDist = threshold
    stops.forEach((stop, i) => {
      const d = Math.abs(stop.t - t)
      if (d <= bestDist) {
        bestDist = d
        best = i
      }
    })
    return best
  }

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return
    event.preventDefault()
    event.currentTarget.setPointerCapture(event.pointerId)

    const hit = hitHandle(event.clientX)
    if (hit != null) {
      dragIndex.current = hit
      setSelected(hit)
      return
    }

    if (stops.length >= MAX_STOPS) return
    const t = tFromEvent(event.clientX)
    const next = [...stops, { t, color: sampleGradient(stops, t) }]
    stopsRef.current = next
    setStops(next)
    dragIndex.current = next.length - 1
    pendingCommit.current = true
    setSelected(next.length - 1)
  }

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    const i = dragIndex.current
    if (i == null) return
    didDrag.current = true
    const t = tFromEvent(event.clientX)
    setStops((prev) => {
      const next = prev.map((stop, idx) => (idx === i ? { ...stop, t } : stop))
      stopsRef.current = next
      return next
    })
  }

  const onPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    if (dragIndex.current == null) return
    dragIndex.current = null
    if (event.currentTarget.hasPointerCapture(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId)
    }
    if (didDrag.current || pendingCommit.current) emit(stopsRef.current)
    didDrag.current = false
    pendingCommit.current = false
  }

  const selectedStop = stops[selected] ?? stops[0]
  const canRemove = stops.length > MIN_STOPS
  const canAdd = stops.length < MAX_STOPS

  const addInLargestGap = () => {
    if (!canAdd) return
    const ordered = [...stops].sort((a, b) => a.t - b.t)
    let gapStart = ordered[0]
    let gapEnd = ordered[ordered.length - 1]
    let gap = 0
    for (let i = 1; i < ordered.length; i++) {
      const d = ordered[i].t - ordered[i - 1].t
      if (d > gap) {
        gap = d
        gapStart = ordered[i - 1]
        gapEnd = ordered[i]
      }
    }
    const t = clamp01((gapStart.t + gapEnd.t) / 2)
    const next = [...stops, { t, color: sampleGradient(stops, t) }]
    setSelected(next.length - 1)
    emit(next)
  }

  const removeSelected = () => {
    if (!canRemove) return
    const next = stops.filter((_, i) => i !== selected)
    setSelected(Math.min(selected, next.length - 1))
    emit(next)
  }

  const selectValue = value.type === 'preset' ? value.name : 'custom'

  return (
    <div className="field grad-editor">
      <span id={labelId}>Gradient</span>
      <select
        aria-labelledby={labelId}
        value={selectValue}
        onChange={(e) => {
          const v = e.target.value
          if (v === 'custom') {
            onChange({
              type: 'custom',
              stops: resolveGradientStops(value).map((s) => ({ ...s })),
            })
            return
          }
          if (isGradientName(v)) onChange({ type: 'preset', name: v })
        }}
      >
        {GRADIENTS.map((name) => (
          <option key={name} value={name}>
            {name.replaceAll('_', ' ')}
          </option>
        ))}
        <option value="custom">Custom</option>
      </select>

      <div
        ref={trackRef}
        className="grad-track"
        role="group"
        tabIndex={0}
        aria-label="Gradient stops. Click to add a color, drag to move."
        style={{ background: stopsToCss(stops) }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onPointerCancel={onPointerUp}
        onKeyDown={(e) => {
          if (!selectedStop) return
          if (e.key === 'Delete' || e.key === 'Backspace') {
            e.preventDefault()
            removeSelected()
            return
          }
          const step = e.shiftKey ? 0.05 : 0.01
          if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
            e.preventDefault()
            const delta = e.key === 'ArrowLeft' ? -step : step
            const next = stops.map((stop, i) =>
              i === selected ? { ...stop, t: clamp01(stop.t + delta) } : stop,
            )
            emit(next)
          }
        }}
      >
        {stops.map((stop, i) => (
          <span
            key={`${i}-${stop.color}`}
            className={`grad-handle ${i === selected ? 'on' : ''}`}
            style={{ left: `${stop.t * 100}%`, background: stop.color }}
          />
        ))}
      </div>

      {selectedStop && (
        <div className="grad-tools">
          <label className="grad-color" title="Stop color">
            <input
              type="color"
              value={selectedStop.color}
              onChange={(e) => {
                const color = e.target.value
                emit(stops.map((stop, i) => (i === selected ? { ...stop, color } : stop)))
              }}
            />
          </label>
          <label className="grad-pos">
            <span className="sr-only">Stop position</span>
            <input
              type="number"
              min={0}
              max={100}
              step={1}
              value={Math.round(selectedStop.t * 100)}
              onChange={(e) => {
                const n = Number(e.target.value)
                if (!Number.isFinite(n)) return
                emit(
                  stops.map((stop, i) =>
                    i === selected ? { ...stop, t: clamp01(n / 100) } : stop,
                  ),
                )
              }}
            />
            <span>%</span>
          </label>
          <button type="button" onClick={addInLargestGap} disabled={!canAdd}>
            Add
          </button>
          <button type="button" onClick={removeSelected} disabled={!canRemove}>
            Remove
          </button>
        </div>
      )}
      <p className="hint">Click the bar to add a color. Drag a handle to move it.</p>
    </div>
  )
}
