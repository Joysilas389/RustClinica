// Full experiment records kept in this browser (IndexedDB), so results, explanations and GlassBox
// traces survive a reload. Nothing leaves the device. Records from the synthetic sample are always
// kept; records from the user's own data only when the user opts in (they contain patient-level
// predictions and a preview of the first rows). Integrity is re-checked in Rust on every load.
import type { ExperimentRecord } from './types';
import { recordJson } from './engine';

const DB = 'rustclinica';
const STORE = 'records';
const POLICY_KEY = 'rustclinica.keepOwnData.v1';

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    if (typeof indexedDB === 'undefined') return reject(new Error('IndexedDB is not available'));
    const req = indexedDB.open(DB, 1);
    req.onupgradeneeded = () => req.result.createObjectStore(STORE);
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function tx<T>(mode: IDBTransactionMode, fn: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await open();
  try {
    return await new Promise<T>((resolve, reject) => {
      const t = db.transaction(STORE, mode);
      const req = fn(t.objectStore(STORE));
      t.oncomplete = () => resolve(req.result);
      t.onerror = () => reject(t.error);
      t.onabort = () => reject(t.error);
    });
  } finally {
    db.close();
  }
}

export const recordStore = {
  /** Store a record as JSON text (exactly what the engine produced). */
  save: (r: ExperimentRecord) => tx('readwrite', (s) => s.put(recordJson(r), r.experiment_id)).then(() => undefined),
  /** The stored JSON text, or null. */
  load: (id: string) => tx<string | undefined>('readonly', (s) => s.get(id)).then((v) => v ?? null),
  remove: (id: string) => tx('readwrite', (s) => s.delete(id)).then(() => undefined),
  clear: () => tx('readwrite', (s) => s.clear()).then(() => undefined),
  ids: () => tx<IDBValidKey[]>('readonly', (s) => s.getAllKeys()).then((k) => k.map(String)),
};

/** Whether records from the user's own (non-sample) data are kept. Off unless the user turns it on. */
export const keepOwnData = {
  get: () => {
    try {
      return localStorage.getItem(POLICY_KEY) === 'yes';
    } catch {
      return false;
    }
  },
  set: (v: boolean) => {
    try {
      localStorage.setItem(POLICY_KEY, v ? 'yes' : 'no');
    } catch {
      /* storage disabled */
    }
  },
};
