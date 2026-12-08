/** Where the library keeps its state, supplied by the application: keys start with `pwc/`, values are JSON. */
export interface Storage {
  get(key: string): Promise<string | undefined>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
}

export type Kind = "invitation" | "pairing";
type Index = Record<Kind, string[]>;

const INDEX = "pwc/index";
const key = (kind: Kind, id: string) => `pwc/${kind}/${id}`;

// One change at a time per storage, so that the index stays whole.
const queues = new WeakMap<Storage, Promise<unknown>>();

function serial<T>(storage: Storage, step: () => Promise<T>): Promise<T> {
  const result = (queues.get(storage) ?? Promise.resolve()).then(step);
  queues.set(
    storage,
    result.catch(() => undefined),
  );
  return result;
}

async function index(storage: Storage): Promise<Index> {
  const text = await storage.get(INDEX);
  return text === undefined ? { invitation: [], pairing: [] } : JSON.parse(text);
}

export function listRecords(storage: Storage): Promise<Index> {
  return serial(storage, () => index(storage));
}

export function loadRecord<T>(storage: Storage, kind: Kind, id: string): Promise<T | undefined> {
  return serial(storage, async () => {
    const text = await storage.get(key(kind, id));
    return text === undefined ? undefined : JSON.parse(text);
  });
}

/** Writes the record, then lists it in the index. */
export function saveRecord(storage: Storage, kind: Kind, id: string, record: object): Promise<void> {
  return serial(storage, async () => {
    await storage.set(key(kind, id), JSON.stringify(record));
    const i = await index(storage);
    if (!i[kind].includes(id)) {
      i[kind].push(id);
      await storage.set(INDEX, JSON.stringify(i));
    }
  });
}

/** Removes the record from the index, then deletes it. */
export function deleteRecord(storage: Storage, kind: Kind, id: string): Promise<void> {
  return serial(storage, async () => {
    const i = await index(storage);
    if (i[kind].includes(id)) {
      i[kind] = i[kind].filter((x) => x !== id);
      await storage.set(INDEX, JSON.stringify(i));
    }
    await storage.delete(key(kind, id));
  });
}

/** Replaces the invitation `id` with the pairing `id`. */
export function promoteRecord(storage: Storage, id: string, record: object): Promise<void> {
  return serial(storage, async () => {
    await storage.set(key("pairing", id), JSON.stringify(record));
    const i = await index(storage);
    i.invitation = i.invitation.filter((x) => x !== id);
    if (!i.pairing.includes(id)) {
      i.pairing.push(id);
    }
    await storage.set(INDEX, JSON.stringify(i));
    await storage.delete(key("invitation", id));
  });
}
