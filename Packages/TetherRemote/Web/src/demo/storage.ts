// The demo keeps the page's preferences in memory, never in the visitor's storage: the page reads
// and writes `localStorage` and `sessionStorage` as usual, and this module puts an in-memory
// stand-in in place of both before the page is loaded (storage the browser blocks, as in a
// third-party frame, makes no difference). It starts with what a browser paired with the demo
// host would hold, and with the theme the embedding page asked for in `?theme=light|dark`.

import { CLIENT_ID, CLIENT_NAME, HOST_ID, HOST_NAME, HOST_PUBLIC_KEY } from './identity.ts';

/** `Storage`, in memory. */
export class MemoryStorage implements Storage {
  #items = new Map<string, string>();

  get length(): number { return this.#items.size; }
  key(index: number): string | null { return [...this.#items.keys()][index] ?? null; }
  getItem(key: string): string | null { return this.#items.get(String(key)) ?? null; }
  setItem(key: string, value: string): void { this.#items.set(String(key), String(value)); }
  removeItem(key: string): void { this.#items.delete(String(key)); }
  clear(): void { this.#items.clear(); }
}

function base64(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes));
}

/** The theme `?theme=light|dark` asks for, if any. */
export function requestedTheme(search = location.search): 'light' | 'dark' | null {
  const theme = new URLSearchParams(search).get('theme');
  return theme === 'light' || theme === 'dark' ? theme : null;
}

/** What the page's storage holds as the demo opens. */
export function seededStorage(theme: 'light' | 'dark' | null): MemoryStorage {
  const storage = new MemoryStorage();
  storage.setItem('tether.remote.v1', JSON.stringify({
    clientId: CLIENT_ID,
    clientName: CLIENT_NAME,
    privateKey: base64(new Uint8Array(32)),
    publicKey: base64(new Uint8Array(32)),
    hosts: {
      [HOST_ID]: { name: HOST_NAME, publicKey: base64(HOST_PUBLIC_KEY), pairedAt: '2026-01-01T00:00:00.000Z' },
    },
  }));
  if (theme) storage.setItem('tether.remote.themeMode', theme);
  return storage;
}

/** Puts in-memory storage in place of the browser's, for the whole page. */
export function installMemoryStorage(): void {
  const local = seededStorage(requestedTheme());
  for (const [name, value] of [['localStorage', local], ['sessionStorage', new MemoryStorage()]] as const) {
    Object.defineProperty(window, name, { value, configurable: true, enumerable: true, writable: false });
  }
}
