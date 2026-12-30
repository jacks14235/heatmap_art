import { useCallback, useLayoutEffect, useRef, useState } from 'react'
import { viewFromFracs, type RegionSpec, type ViewBounds } from './options'

const idleDelay = 200

export function useWheelZoom(
  bounds: ViewBounds | null,
  patch: (next: { region: RegionSpec }) => void,
) {
  const frameRef = useRef<HTMLDivElement>(null)
  const timer = useRef<number | undefined>(undefined)
  const zoomPending = useRef(false)
  const [scrolling, setScrolling] = useState(false)
  const transform = useRef({ scale: 1, x: 0, y: 0 })
  const resetZoom = useCallback(() => {
    window.clearTimeout(timer.current)
    timer.current = undefined
    zoomPending.current = false
    transform.current = { scale: 1, x: 0, y: 0 }
    frameRef.current?.style.removeProperty('--wheel-transform')
    setScrolling(false)
  }, [])

  const zoomBy = useCallback((factor: number, fx = 0.5, fy = 0.5) => {
    const frame = frameRef.current
    if (!frame || !bounds) return
    const lonSpan = bounds.brLon - bounds.ulLon
    if (lonSpan <= 0) return
    const previous = transform.current
    const minimum = Math.min(1, Math.max(1 / 16, lonSpan / 360))
    const maximum = Math.max(1, Math.min(64, lonSpan / 0.0001))
    const scale = Math.max(minimum, Math.min(maximum, previous.scale * factor))
    if (scale === previous.scale) return

    // Store translation in frame fractions to keep the cursor's geographic
    // anchor fixed, even when the cursor moves between wheel events.
    const x = fx + (previous.x - fx) * scale / previous.scale
    const y = fy + (previous.y - fy) * scale / previous.scale
    zoomPending.current = true
    transform.current = { scale, x, y }
    frame.style.setProperty('--wheel-transform', `translate(${x * 100}%, ${y * 100}%) scale(${scale})`)
    if (!timer.current) setScrolling(true)
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => {
      timer.current = undefined
      setScrolling(false)
      const region = viewFromFracs(bounds, -x / scale, -y / scale, (1 - x) / scale, (1 - y) / scale)
      patch({ region })
    }, idleDelay)
  }, [bounds, patch])

  useLayoutEffect(() => {
    const frame = frameRef.current
    if (!frame || !bounds) return
    const wheel = (event: WheelEvent) => {
      if (!event.deltaY || event.buttons) return
      event.preventDefault()
      const rect = frame.getBoundingClientRect()
      const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? rect.height : 1
      const delta = Math.max(-300, Math.min(300, event.deltaY * unit))
      const factor = Math.exp(-delta * (event.ctrlKey ? 0.01 : 0.0025))
      zoomBy(factor, (event.clientX - rect.left) / rect.width, (event.clientY - rect.top) / rect.height)
    }
    frame.addEventListener('wheel', wheel, { passive: false })
    return () => {
      frame.removeEventListener('wheel', wheel)
      resetZoom()
    }
  }, [bounds, zoomBy, resetZoom])

  return { frameRef, scrolling, timer, zoomPending, resetZoom, zoomBy }
}
