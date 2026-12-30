import { zipSync } from 'fflate'
import {
  parseSettingsFile,
  settingsForExport,
  type RenderOptions,
  type ViewBounds,
} from './options'

declare global {
  interface Window {
    showDirectoryPicker?: (options?: {
      mode?: 'read' | 'readwrite'
    }) => Promise<FileSystemDirectoryHandle>
    showOpenFilePicker?: (options?: {
      id?: string
      types?: Array<{ accept: Record<string, string[]> }>
      multiple?: boolean
    }) => Promise<FileSystemFileHandle[]>
  }
}

export const SETTINGS_FILENAME = 'settings.json'

export interface ProjectSettingsPayload {
  version: 1
  exportName?: string
  options: RenderOptions
}

export interface LoadedProject {
  options: RenderOptions
  exportName: string | null
}

export function defaultExportName(options: RenderOptions): string {
  const kind = options.algorithm === 'heatmap' ? 'heatmap' : 'common-paths'
  return `${kind}-${options.background.replace('#', '')}`
}

export function sanitizeExportName(name: string): string {
  const trimmed = name.trim().replace(/[/\\?%*:|"<>]/g, '-').replace(/\.+$/, '')
  return trimmed || 'export'
}

export function buildSettingsPayload(
  options: RenderOptions,
  viewBounds: ViewBounds | null | undefined,
  exportName: string,
): ProjectSettingsPayload {
  return {
    version: 1,
    exportName,
    options: settingsForExport(options, viewBounds),
  }
}

function settingsJson(payload: ProjectSettingsPayload): string {
  return JSON.stringify(payload, null, 2)
}

async function writeBlob(
  dir: FileSystemDirectoryHandle,
  filename: string,
  data: BlobPart,
): Promise<void> {
  const file = await dir.getFileHandle(filename, { create: true })
  const writable = await file.createWritable()
  await writable.write(data)
  await writable.close()
}

function downloadBlob(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  a.click()
  URL.revokeObjectURL(url)
}

function saveAsZip(
  exportName: string,
  png: ArrayBuffer,
  tiff: ArrayBuffer,
  settings: string,
) {
  const prefix = `${exportName}/`
  const zipped = zipSync({
    [`${prefix}${exportName}.png`]: new Uint8Array(png),
    [`${prefix}${exportName}.tif`]: new Uint8Array(tiff),
    [`${prefix}${SETTINGS_FILENAME}`]: new TextEncoder().encode(settings),
  })
  downloadBlob(new Blob([zipped], { type: 'application/zip' }), `${exportName}.zip`)
}

export async function saveProject(params: {
  exportName: string
  png: ArrayBuffer
  tiff: ArrayBuffer
  options: RenderOptions
  viewBounds: ViewBounds | null
}): Promise<'directory' | 'zip'> {
  const exportName = sanitizeExportName(params.exportName)
  const settings = settingsJson(
    buildSettingsPayload(params.options, params.viewBounds, exportName),
  )

  if (window.showDirectoryPicker) {
    try {
      const parent = await window.showDirectoryPicker({ mode: 'readwrite' })
      const dir = await parent.getDirectoryHandle(exportName, { create: true })
      await writeBlob(dir, `${exportName}.png`, params.png)
      await writeBlob(dir, `${exportName}.tif`, params.tiff)
      await writeBlob(dir, SETTINGS_FILENAME, settings)
      return 'directory'
    } catch (err) {
      if (err instanceof DOMException && err.name === 'AbortError') {
        throw err
      }
    }
  }

  saveAsZip(exportName, params.png, params.tiff, settings)
  return 'zip'
}

function parsePayload(text: string): ProjectSettingsPayload {
  const raw = JSON.parse(text) as unknown
  if (raw && typeof raw === 'object' && 'options' in raw) {
    const rec = raw as Record<string, unknown>
    return {
      version: 1,
      exportName:
        typeof rec.exportName === 'string' ? sanitizeExportName(rec.exportName) : undefined,
      options: parseSettingsFile(text),
    }
  }
  return {
    version: 1,
    options: parseSettingsFile(text),
  }
}

async function loadSettingsFile(file: File): Promise<LoadedProject> {
  const text = await file.text()
  const payload = parsePayload(text)
  return {
    options: payload.options,
    exportName: payload.exportName ?? null,
  }
}

export async function pickAndLoadProject(): Promise<LoadedProject> {
  if (window.showOpenFilePicker) {
    try {
      const [handle] = await window.showOpenFilePicker({
        types: [{ accept: { 'application/json': ['.json'] } }],
        multiple: false,
      })
      return loadSettingsFile(await handle.getFile())
    } catch (err) {
      if (err instanceof DOMException && err.name === 'AbortError') {
        throw err
      }
    }
  }

  return new Promise((resolve, reject) => {
    const input = document.createElement('input')
    input.type = 'file'
    input.accept = '.json,application/json'
    input.onchange = () => {
      const picked = input.files?.[0]
      if (!picked) {
        reject(new DOMException('Aborted', 'AbortError'))
        return
      }
      void loadSettingsFile(picked).then(resolve).catch(reject)
    }
    input.click()
  })
}
