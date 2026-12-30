import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import type { KeyboardEvent, PointerEvent } from 'react'
import { drawArtwork, fitBox, type ArtworkBox } from './artwork'
import type { RenderOptions, ViewBounds } from './options'
import type { ItemId, Position } from './printOptions'

interface Props {
  options: RenderOptions
  view: ViewBounds
  mileage: string
  disabled: boolean
  onMove: (id: ItemId, position: Position) => void
  onDragging: (active: boolean) => void
}

interface Drag {
  box: ArtworkBox
  target: HTMLButtonElement
  pointerId: number
  startX: number
  startY: number
  frame: DOMRect
}

export default function ArtworkLayer({ options, view, mileage, disabled, onMove, onDragging }: Props) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const dragRef = useRef<Drag | null>(null)
  const [draft, setDraft] = useState<ArtworkBox | null>(null)
  const [boxes, setBoxes] = useState<ArtworkBox[]>([])

  useLayoutEffect(() => {
    const ctx = canvas.current!.getContext('2d')!
    ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height)
    const print = options.print
    const positions = draft ? { ...print.positions, [draft.id]: draft } : print.positions
    setBoxes(drawArtwork(ctx, { ...options, print: { ...print, positions } }, view, mileage))
  }, [options, view, mileage, draft])

  const cancel = useCallback(() => {
    const drag = dragRef.current
    if (!drag) return
    dragRef.current = null
    setDraft(null)
    onDragging(false)
    if (drag.target.hasPointerCapture(drag.pointerId)) {
      drag.target.releasePointerCapture(drag.pointerId)
    }
  }, [onDragging])

  useEffect(() => {
    function escape(e: globalThis.KeyboardEvent) {
      if (e.key === 'Escape' && dragRef.current) {
        e.preventDefault()
        cancel()
      }
    }
    window.addEventListener('keydown', escape)
    window.addEventListener('blur', cancel)
    return () => {
      window.removeEventListener('keydown', escape)
      window.removeEventListener('blur', cancel)
      cancel()
    }
  }, [cancel])

  function start(e: PointerEvent<HTMLButtonElement>, box: ArtworkBox) {
    if (e.shiftKey || e.button !== 0) return
    e.stopPropagation()
    if (disabled || dragRef.current) return
    e.preventDefault()
    e.currentTarget.setPointerCapture(e.pointerId)
    dragRef.current = {
      box, target: e.currentTarget, pointerId: e.pointerId,
      startX: e.clientX, startY: e.clientY, frame: canvas.current!.getBoundingClientRect(),
    }
    setDraft(box)
    onDragging(true)
  }

  function move(e: PointerEvent<HTMLButtonElement>, commit: boolean) {
    const drag = dragRef.current
    if (!drag || drag.pointerId !== e.pointerId) return
    const { box, startX, startY, frame } = drag
    const next = fitBox({
      ...box,
      x: box.x + (e.clientX - startX) * 1000 / frame.width,
      y: box.y + (e.clientY - startY) * 1000 / frame.height,
    }, options)
    if (!commit) {
      setDraft(next)
      return
    }
    cancel()
    if (next.x !== box.x || next.y !== box.y) {
      onMove(box.id, { x: next.x, y: next.y })
    }
  }

  function nudge(e: KeyboardEvent<HTMLButtonElement>, box: ArtworkBox) {
    if (disabled || dragRef.current) return
    const step = e.shiftKey ? 10 : 1
    let { x, y } = box
    switch (e.key) {
      case 'ArrowLeft': x -= step; break
      case 'ArrowRight': x += step; break
      case 'ArrowUp': y -= step; break
      case 'ArrowDown': y += step; break
      default: return
    }
    e.preventDefault()
    const next = fitBox({ ...box, x, y }, options)
    onMove(box.id, { x: next.x, y: next.y })
  }

  return (
    <div className="artwork-layer">
      <canvas ref={canvas} width={1600} height={1600} aria-hidden="true" />
      {boxes.map(box => (
        <button
          type="button"
          key={box.id}
          aria-label={`Move ${box.name}`}
          title={`Drag to move ${box.name} or use the arrow keys`}
          className={draft?.id === box.id ? 'moving' : ''}
          style={{
            left: `${(box.x - box.width / 2) / 10}%`,
            top: `${(box.y - box.height / 2) / 10}%`,
            width: `${box.width / 10}%`,
            height: `${box.height / 10}%`,
          }}
          onPointerDown={e => start(e, box)}
          onPointerMove={e => move(e, false)}
          onPointerUp={e => move(e, true)}
          onLostPointerCapture={cancel}
          onPointerCancel={cancel}
          onKeyDown={e => nudge(e, box)}
        />
      ))}
    </div>
  )
}
