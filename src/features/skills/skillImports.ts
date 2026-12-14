import type { Skill } from './browserScan'

export interface ImportableSkill extends Skill {
  remoteUrl?: string
  importId?: string
}

interface SavedSkill {
  id: string
  savedAt: number
  skill: ImportableSkill
}

const storeName = 'manifests'

export function canUseImportLibrary() {
  return location.protocol !== 'file:' && Boolean(globalThis.indexedDB && globalThis.crypto?.subtle)
}

function openDatabase() {
  return new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('ai-skill-hub', 1)
    request.onupgradeneeded = () => request.result.createObjectStore(storeName, { keyPath: 'id' })
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error)
  })
}

async function transact<Result>(mode: IDBTransactionMode, operation: (store: IDBObjectStore) => IDBRequest<Result>) {
  const database = await openDatabase()
  try {
    return await new Promise<Result>((resolve, reject) => {
      const transaction = database.transaction(storeName, mode)
      const request = operation(transaction.objectStore(storeName))
      transaction.oncomplete = () => resolve(request.result)
      transaction.onabort = () => reject(transaction.error ?? new Error('匯入庫操作中止'))
    })
  } finally {
    database.close()
  }
}

export async function saveImportedSkill(skill: ImportableSkill) {
  const identity = JSON.stringify([skill.remoteUrl ?? null, skill.path, skill.source])
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(identity))
  const id = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('')
  const record: SavedSkill = { id, savedAt: Date.now(), skill }
  await transact('readwrite', store => store.put(record))
  return id
}

export async function readImportedSkills() {
  const entries: SavedSkill[] = await transact('readonly', store => store.getAll())
  return entries
    .sort((left, right) => right.savedAt - left.savedAt || left.id.localeCompare(right.id))
    .map(entry => ({ ...entry.skill, importId: entry.id }))
}
