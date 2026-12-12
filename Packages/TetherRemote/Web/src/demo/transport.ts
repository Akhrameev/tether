// The demo build's `lib/transport.ts` (put in its place by the Vite demo build, see
// `vite.config.ts`): the page reaches the in-page demo host instead of a Mac. Nothing is fetched
// and no socket is opened; the "socket" is `DemoSocket`, which only tells the page's connection
// that the demo host's events are waiting.

import { DemoSocket } from './client.ts';
import { HOST_ID, HOST_NAME } from './identity.ts';

export interface HostConfig {
  hostId: string;
  hostName: string;
  versions: { min: number; max: number };
}

export const MAX_MESSAGE_BYTES = 1024 * 1024;

export const HANDSHAKE_TIMEOUT_MS = 15_000;

/** What the page says on a page served over plain http, where browsers withhold what it needs. */
export const INSECURE_CONTEXT_MESSAGE: string = 'Open this demo over https: browsers show its screens only on secure pages.';

/** The demo host's settings, as a Mac's `/config.json` would give them. */
export async function loadConfig(): Promise<HostConfig> {
  return { hostId: HOST_ID, hostName: HOST_NAME, versions: { min: 1, max: 7 } };
}

/** The address a real host's socket would have; the demo opens none. */
export function webSocketURL(pageLocation: Pick<Location, 'protocol' | 'host'> = location): string {
  const scheme = pageLocation.protocol === 'https:' ? 'wss:' : 'ws:';
  return `${scheme}//${pageLocation.host}/ws`;
}

/** A socket to the in-page demo host. */
export function openSocket(): WebSocket {
  return new DemoSocket() as unknown as WebSocket;
}

export function writeBytes(_socket: Pick<WebSocket, 'send'>, _bytes: Uint8Array): void {
  // Messages reach the demo host through the client; there are no bytes to write.
}

/** The demo is paired already, and leaves the address alone. */
export function takePairingCode(): string | null {
  return null;
}
