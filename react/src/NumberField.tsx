import { useEffect, useRef, useState } from 'react'

type Props = {
  label: string
  value: number
  onChange: (n: number) => void
  min?: number
  max?: number
  step?: number
}

function isDraft(raw: string) {
  return raw === '' || raw === '-' || raw === '.' || raw === '-.' || raw.endsWith('.')
}

function parseNumber(raw: string): number | null {
  if (isDraft(raw)) return null
  const n = Number(raw)
  return Number.isFinite(n) ? n : null
}

function clamp(n: number, min?: number, max?: number) {
  let next = n
  if (min != null && next < min) next = min
  if (max != null && next > max) next = max
  return next
}

function nudge(n: number, delta: number, min?: number, max?: number) {
  const step = Math.abs(delta) || 1
  const decimals = (String(step).split('.')[1] ?? '').length
  const next = Number((n + delta).toFixed(decimals))
  return clamp(next, min, max)
}

export default function NumberField({ label, value, onChange, min, max, step }: Props) {
  const [draft, setDraft] = useState(String(value))
  const focused = useRef(false)

  useEffect(() => {
    if (!focused.current) setDraft(String(value))
  }, [value])

  const commit = (raw: string, { clampOnInvalid = false } = {}) => {
    const parsed = parseNumber(raw)
    if (parsed == null) {
      if (clampOnInvalid) setDraft(String(value))
      return
    }
    const next = clamp(parsed, min, max)
    setDraft(String(next))
    if (next !== value) onChange(next)
  }

  return (
    <label className="field">
      <span>{label}</span>
      <input
        type="text"
        inputMode="decimal"
        autoComplete="off"
        spellCheck={false}
        value={draft}
        onFocus={() => {
          focused.current = true
        }}
        onChange={(e) => {
          const raw = e.target.value
          if (raw !== '' && !/^-?\d*\.?\d*$/.test(raw)) return
          setDraft(raw)
          const parsed = parseNumber(raw)
          if (parsed == null) return
          const next = clamp(parsed, min, max)
          if (next !== value) onChange(next)
        }}
        onBlur={() => {
          focused.current = false
          commit(draft, { clampOnInvalid: true })
        }}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.currentTarget.blur()
            return
          }
          if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return
          e.preventDefault()
          const base = parseNumber(draft) ?? value
          const delta = (step ?? 1) * (e.key === 'ArrowUp' ? 1 : -1)
          const next = nudge(base, delta, min, max)
          setDraft(String(next))
          if (next !== value) onChange(next)
        }}
      />
    </label>
  )
}
