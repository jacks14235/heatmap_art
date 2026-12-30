import { useCallback, useEffect, useRef, useState, type DragEvent } from 'react'
import { readZipHandles, saveZipHandles, type ZipHandle } from './zipStorage'

interface Props {
  busy: boolean
  loaded: boolean
  names: string[]
  onLoad: (files: File[]) => void
}

type DropItem = DataTransferItem & {
  getAsFileSystemHandle?: () => Promise<ZipHandle | FileSystemDirectoryHandle | null>
}

const unavailable = 'Could not reopen the ZIP. Select it again or choose another export.'

function zipFiles(files: FileList | File[]) {
  return Array.from(files).filter(file => file.name.toLowerCase().endsWith('.zip') || file.type === 'application/zip')
}

export default function ZipPicker({ busy, loaded, names, onLoad }: Props) {
  const input = useRef<HTMLInputElement>(null)
  const [dragOver, setDragOver] = useState(false)
  const fileNames = names
  const [remembered, setRemembered] = useState<ZipHandle[]>([])
  const [reopen, setReopen] = useState(false)
  const [opening, setOpening] = useState(Boolean(window.showOpenFilePicker))
  const [notice, setNotice] = useState('')
  // undefined leaves storage alone on restore, null clears it for an ordinary input.
  const pending = useRef<ZipHandle[] | null | undefined>(undefined)
  const disabled = busy || opening

  const load = useCallback((files: File[], handles?: ZipHandle[] | null) => {
    if (!files.length) return
    pending.current = handles
    setNotice('')
    onLoad(files)
  }, [onLoad])

  useEffect(() => {
    if (!window.showOpenFilePicker) return
    let cancelled = false
    async function restore() {
      const handles = await readZipHandles().catch(() => [])
      if (!handles.length || cancelled) return
      setRemembered(handles)
      setReopen(true)
      // Requesting permission requires a click. Only read silently if already allowed.
      const allowed = await Promise.all(handles.map(handle => handle.queryPermission()))
      if (allowed.some(state => state !== 'granted') || cancelled) return
      const files = await Promise.all(handles.map(handle => handle.getFile()))
      if (!cancelled) {
        setReopen(false)
        load(files)
      }
    }
    void restore()
      .catch(() => { if (!cancelled) setNotice(unavailable) })
      .finally(() => { if (!cancelled) setOpening(false) })
    return () => { cancelled = true }
  }, [load])

  const remember = useCallback(async (handles: ZipHandle[] | null) => {
    try {
      await saveZipHandles(handles)
      setRemembered(handles ?? [])
      setReopen(false)
      setNotice('')
    } catch {
      setNotice(handles?.length ? 'This browser could not remember the ZIP.' : 'Could not forget the saved ZIP.')
    }
  }, [])

  // Only replace the last working reference once the worker accepts a new export.
  useEffect(() => {
    if (!loaded || pending.current === undefined) return
    const handles = pending.current
    pending.current = undefined
    if (handles?.length || remembered.length) void remember(handles)
  }, [loaded, remembered.length, remember])

  async function choose() {
    if (!window.showOpenFilePicker) return input.current?.click()
    setOpening(true)
    let handles: FileSystemFileHandle[]
    try {
      handles = await window.showOpenFilePicker({
        id: 'activity-zip',
        types: [{ accept: { 'application/zip': ['.zip'] } }],
        multiple: true,
      })
    } catch (error) {
      setOpening(false)
      if (error instanceof DOMException && error.name === 'AbortError') return
      // Embedded pages can expose the picker but block its use.
      return input.current?.click()
    }
    try {
      const files = await Promise.all(handles.map(handle => handle.getFile()))
      load(files, handles as ZipHandle[])
    } catch {
      setNotice('Could not open the ZIP. Select the file again.')
    } finally {
      setOpening(false)
    }
  }

  async function reopenZips(handles: ZipHandle[]) {
    setOpening(true)
    try {
      const allowed = await Promise.all(handles.map(handle => handle.requestPermission()))
      if (allowed.some(state => state !== 'granted')) {
        setNotice('Read access was denied. Select the ZIP again to allow access.')
        return
      }
      load(await Promise.all(handles.map(handle => handle.getFile())))
      setReopen(false)
    } catch {
      setNotice(unavailable)
    } finally {
      setOpening(false)
    }
  }

  async function drop(event: DragEvent) {
    event.preventDefault()
    setDragOver(false)
    const files = zipFiles(event.dataTransfer.files)
    if (!files.length || disabled) return
    setOpening(true)
    const handles: ZipHandle[] = []
    try {
      for (const item of Array.from(event.dataTransfer.items)) {
        if (item.kind !== 'file') continue
        const entry = await (item as DropItem).getAsFileSystemHandle?.()
        if (entry?.kind === 'file') handles.push(entry)
      }
    } catch {
      // A drop can still supply a readable file without a reusable handle.
    }
    load(files, handles.length === files.length ? handles : null)
    setOpening(false)
  }

  const label = fileNames.length === 0
    ? 'Drop export zips'
    : fileNames.length === 1
      ? fileNames[0]
      : `${fileNames.length} zips`

  return (
    <div className="zip-picker">
      <input ref={input} type="file" hidden multiple accept=".zip,application/zip" onChange={e => {
        const files = zipFiles(e.target.files ?? [])
        if (files.length) load(files, null)
        e.target.value = ''
      }} />
      <button type="button" disabled={disabled}
        className={`drop ${dragOver ? 'over' : ''}`}
        onClick={choose}
        onDragOver={e => { e.preventDefault(); setDragOver(true) }}
        onDragLeave={() => setDragOver(false)}
        onDrop={drop}
      >
        <strong>{label}</strong>
        <span>Strava, Garmin, or Samsung Health ZIP with FIT, GPX, or exercise JSON</span>
      </button>
      {fileNames.length > 1 && (
        <ul className="zip-names">
          {fileNames.map(name => <li key={name}>{name}</li>)}
        </ul>
      )}
      {remembered.length > 0 && (
        <div className="zip-memory">
          {reopen
            ? <button type="button" disabled={disabled} onClick={() => reopenZips(remembered)}>
                Reopen {remembered.length === 1 ? remembered[0].name : `${remembered.length} zips`}
              </button>
            : <span>{remembered.every(handle => fileNames.includes(handle.name)) ? 'Remembered in this browser' : `Remembered ${remembered.map(handle => handle.name).join(', ')}`}</span>}
          <button type="button" disabled={disabled} onClick={() => remember(null)}>Forget</button>
        </div>
      )}
      {notice && <p role="status" className="status err">{notice}</p>}
    </div>
  )
}
