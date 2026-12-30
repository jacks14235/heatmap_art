// Keep references to the original exports only. Each ZIP can be several GB.
const STORE = 'handles'
const KEY = 'activity-zips'
const LEGACY_KEY = 'activity-zip'

export interface ZipHandle extends FileSystemFileHandle {
  queryPermission(): Promise<PermissionState>
  requestPermission(): Promise<PermissionState>
}

function transaction<T>(mode: IDBTransactionMode, run: (store: IDBObjectStore) => IDBRequest<T>) {
  return new Promise<T>((resolve, reject) => {
    const open = indexedDB.open('heatmap-studio', 1)
    open.onupgradeneeded = () => open.result.createObjectStore(STORE)
    open.onerror = () => reject(open.error)
    open.onsuccess = () => {
      const db = open.result
      try {
        const tx = db.transaction(STORE, mode)
        const request = run(tx.objectStore(STORE))
        tx.oncomplete = () => resolve(request.result)
        tx.onabort = () => reject(tx.error)
      } catch (error) {
        reject(error)
      } finally {
        db.close()
      }
    }
  })
}

export async function readZipHandles(): Promise<ZipHandle[]> {
  const stored = await transaction<ZipHandle[] | ZipHandle | undefined>('readonly', store => store.get(KEY))
  if (Array.isArray(stored)) return stored
  const legacy = await transaction<ZipHandle | undefined>('readonly', store => store.get(LEGACY_KEY))
  return legacy ? [legacy] : []
}

export async function saveZipHandles(handles: ZipHandle[] | null) {
  if (handles?.length) {
    await transaction('readwrite', store => store.put(handles, KEY))
    await transaction('readwrite', store => store.delete(LEGACY_KEY))
  } else {
    await transaction('readwrite', store => store.delete(KEY))
    await transaction('readwrite', store => store.delete(LEGACY_KEY))
  }
}
