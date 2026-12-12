// Starts the demo host when the page first asks for its protocol (see `protocol.ts`), and connects
// it to the page around the frame, if there is one.
//
// Messages from the embedding page (same origin only, `window.parent` only):
//
//   { source: 'tether-landing', running: false }   stop the agent and the frames
//   { source: 'tether-landing', running: true }    start them again
//   { source: 'tether-landing', device: '<id>', tap: { x, y } }
//       a tap at that point of the device's screen, in points from its top left corner as it is
//       held; as a tap made in the page, and it pauses the agent. Unknown devices and points off
//       the screen are ignored.
//
// Messages to the embedding page, once per device as the demo starts and whenever a device's
// screen changes:
//
//   { source: 'tether-demo', device: '<id>', model: '<model name>', screen: '<screen>' }
//
// with the screens of `SCREEN_NAMES` in `screens.ts`. The demo also stops by itself while its
// document is hidden.

import { setKeyWanter } from './embed.ts';
import { DemoHost, demoHost } from './host.ts';
import { requestedAppearance } from './storage.ts';
import type { ScreenName } from './screens.ts';

export interface LandingMessage {
  source: 'tether-landing';
  running?: boolean;
  device?: string;
  tap?: { x: number; y: number };
}

export interface DemoMessage {
  source: 'tether-demo';
  device: string;
  model: string;
  screen: ScreenName;
}

/**
 * Applies one message from the embedding page. Returns what it did, for the tests: 'running',
 * 'tap', or null when the message was ignored.
 */
export function applyLandingMessage(host: DemoHost, data: unknown, setLandingRunning: (running: boolean) => void): 'running' | 'tap' | null {
  if (!data || typeof data !== 'object') return null;
  const message = data as Partial<LandingMessage>;
  if (message.source !== 'tether-landing') return null;
  if (typeof message.running === 'boolean') {
    setLandingRunning(message.running);
    return 'running';
  }
  if (typeof message.device === 'string' && message.tap && typeof message.tap === 'object') {
    const { x, y } = message.tap;
    if (typeof x !== 'number' || typeof y !== 'number') return null;
    return host.tapFromParent(message.device, x, y) ? 'tap' : null;
  }
  return null;
}

function prefers(query: string): boolean {
  return typeof matchMedia === 'function' && matchMedia(query).matches;
}

export function startHost(): DemoHost {
  const appearance = requestedAppearance();
  const host = demoHost({
    appearance: appearance ?? (prefers('(prefers-color-scheme: dark)') ? 'dark' : 'light'),
    agent: !prefers('(prefers-reduced-motion: reduce)'),
    transitions: !prefers('(prefers-reduced-motion: reduce)'),
  });
  setKeyWanter(() => host.devices.some((device) => device.app.editing));

  // The devices follow the visitor's appearance, unless the embedding page chose one.
  if (!appearance && typeof matchMedia === 'function') {
    matchMedia('(prefers-color-scheme: dark)').addEventListener('change', (event) => {
      for (const device of host.devices) device.setAppearance(event.matches ? 'dark' : 'light');
    });
  }

  let landingRunning = true;
  const update = () => host.setRunning(landingRunning && !document.hidden);
  document.addEventListener('visibilitychange', update);
  update();

  const parent = window.parent !== window ? window.parent : null;
  if (parent) {
    window.addEventListener('message', (event) => {
      if (event.origin !== location.origin || event.source !== parent) return;
      applyLandingMessage(host, event.data, (running) => {
        landingRunning = running;
        update();
      });
    });
    const post = (message: DemoMessage) => {
      try {
        parent.postMessage(message, location.origin);
      } catch {
        // A parent of another origin does not get them.
      }
    };
    host.onScreen(({ device, screen }) => post({ source: 'tether-demo', device: device.id, model: device.modelName, screen }));
    for (const device of host.devices) {
      post({ source: 'tether-demo', device: device.spec.id, model: device.spec.modelName, screen: device.app.state.screen });
    }
  }
  return host;
}
