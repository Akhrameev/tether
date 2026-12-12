// The demo build's stand-ins for the protocol client and its WebSocket. The page's `Connection`
// drives them exactly as it drives the real ones: it makes a client with `Client.connect`, opens a
// socket, and calls `send` with its messages and `receive` with whatever the socket delivers. Here
// nothing is encrypted or sent anywhere: `send` hands each message to the in-page host, and the
// host's events wait in the client until the socket "delivers" an empty message, on which
// `receive` returns them, as the WebAssembly client returns the events it decrypted.

import type { StreamStatistics, WasmClient } from '../types.ts';

/** The page's messages, as the host receives them: plain objects with a `type`. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type ClientMessage = { type: string; [key: string]: any };

/** What a host gives one connected client. */
export interface HostSession {
  handle(message: ClientMessage): void;
  close(): void;
}

/** Something that can take a connection: the demo host. */
export interface DemoHostLike {
  readonly hostId: string;
  readonly hostName: string;
  readonly version: number;
  /** The key a paired browser remembers for the host; the demo's is made up. */
  readonly hostPublicKey: Uint8Array;
  connect(deliver: (event: object) => void): HostSession;
}

/** The client `Client.connect` made last, which the next `openSocket` belongs to. */
let pendingClient: DemoClient | null = null;

export class DemoClient implements WasmClient {
  #host: DemoHostLike;
  #session: HostSession | null = null;
  #events: object[] = [];
  #socket: DemoSocket | null = null;
  #deliveryScheduled = false;
  #closed = false;
  #frames = new Map<number, { times: number[]; bytes: number[] }>();
  #pairing: boolean;

  /** `pairing` for a client made by `Client.pair`: the demo host accepts any code. */
  constructor(host: DemoHostLike, pairing = false) {
    this.#host = host;
    this.#pairing = pairing;
    pendingClient = this;
  }

  get isClosed(): boolean { return this.#closed; }
  get isEstablished(): boolean { return this.#session !== null; }

  /** Called by the socket once it is open: the session starts at once, with no handshake. */
  attach(socket: DemoSocket): void {
    this.#socket = socket;
  }

  open(): void {
    if (this.#closed || this.#session) return;
    const host = this.#host;
    this.#session = host.connect((event) => this.#push(event));
    if (this.#pairing) {
      this.#push({ type: 'paired', hostId: host.hostId, hostName: host.hostName, hostPublicKey: host.hostPublicKey });
    }
    this.#push({ type: 'established', hostId: host.hostId, hostName: host.hostName, version: host.version });
  }

  #push(event: object): void {
    if (this.#closed) return;
    this.#events.push(event);
    if (this.#deliveryScheduled) return;
    this.#deliveryScheduled = true;
    setTimeout(() => {
      this.#deliveryScheduled = false;
      if (!this.#closed && this.#events.length) this.#socket?.deliver();
    }, 0);
  }

  free(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#events = [];
    const session = this.#session;
    this.#session = null;
    session?.close();
    if (pendingClient === this) pendingClient = null;
  }

  takeOutgoing(): Uint8Array {
    return new Uint8Array(0);
  }

  receive(_bytes: Uint8Array, _nowUs: number): unknown[] {
    return this.#events.splice(0);
  }

  send(message: unknown): void {
    if (this.#closed) throw new Error('The connection is closed.');
    const session = this.#session;
    if (!session) throw new Error('The session is not established yet.');
    // As over a socket: the host sees the message after the page's current task.
    queueMicrotask(() => session.handle(message as ClientMessage));
  }

  ping(_nowUs: number): void {}
  sendFeedback(): void {}

  frameDisplayed(streamId: number, _captureTimeUs: number, sizeBytes: number, nowUs: number): void {
    let entry = this.#frames.get(streamId);
    if (!entry) {
      entry = { times: [], bytes: [] };
      this.#frames.set(streamId, entry);
    }
    entry.times.push(nowUs);
    entry.bytes.push(sizeBytes);
    while (entry.times.length && entry.times[0] < nowUs - 1_000_000) {
      entry.times.shift();
      entry.bytes.shift();
    }
  }

  frameDropped(_streamId: number, _sizeBytes: number): boolean { return false; }
  framesDiscarded(_streamId: number, _count: number, _sizeBytes: number): void {}
  frameSkipped(_streamId: number, _sizeBytes: number): void {}

  /** Frames and bytes shown over the last second; the in-page host has no latency to measure. */
  statistics(streamId: number, nowUs: number): StreamStatistics | undefined {
    const entry = this.#frames.get(streamId);
    if (!entry) return undefined;
    const recent = entry.times.filter((time) => time >= nowUs - 1_000_000).length;
    const bytes = entry.bytes.slice(entry.bytes.length - recent).reduce((sum, size) => sum + size, 0);
    return { fps: recent, bitrateBps: bytes * 8 };
  }

  roundTripMs(): number | undefined { return undefined; }

  /** The host runs on the page's own clock. */
  hostToClientUs(hostUs: number): number | undefined { return hostUs; }
}

/**
 * The socket `openSocket` returns in the demo build. It has the parts of a WebSocket the page's
 * `Connection` uses: `readyState`, the `onopen`, `onmessage` and `onclose` handlers, `send` and
 * `close`.
 */
export class DemoSocket {
  readyState = 0;
  binaryType = 'arraybuffer';
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  #client: DemoClient | null;

  constructor() {
    this.#client = pendingClient;
    pendingClient = null;
    this.#client?.attach(this);
    setTimeout(() => {
      if (this.readyState !== 0) return;
      if (!this.#client) {
        this.readyState = 3;
        this.onclose?.(new CloseEvent('close', { code: 1006 }));
        return;
      }
      this.readyState = 1;
      this.onopen?.(new Event('open'));
      this.#client.open();
    }, 0);
  }

  /** Tells the page's connection that events are waiting in the client. */
  deliver(): void {
    if (this.readyState !== 1) return;
    this.onmessage?.(new MessageEvent('message', { data: new ArrayBuffer(0) }));
  }

  send(_data: unknown): void {
    // Messages reach the host through the client's `send`; the bytes the page writes are empty.
  }

  close(_code?: number): void {
    if (this.readyState >= 2) return;
    this.readyState = 3;
    this.#client = null;
  }
}
