// Checks the demo build of the browser page (Web/src/demo) under Node: the TypeScript geometry
// that replaces the WebAssembly module's, Lakeside's booking flow driven by the page's touch
// messages, the demo host's answers and refusals, the agent at work and its pause, the messages
// exchanged with an embedding page, and the page's own `Connection` running over the demo's
// stand-ins for `lib/protocol.ts` and `lib/transport.ts`. Needs the WebAssembly build
// (Scripts/build-remote-core.sh) for the geometry comparison.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { dirname, join } from 'node:path';
import { test, type TestContext } from 'node:test';
import { fileURLToPath } from 'node:url';
import * as geometry from '../../Web/src/demo/geometry.ts';
import { DemoHost, AGENT_PAUSE_MS, TRANSITION_MS } from '../../Web/src/demo/host.ts';
import { DemoClient, percentile } from '../../Web/src/demo/client.ts';
import type { View } from '../../Web/src/demo/renderer.ts';
import { FIRST_CALL_MS } from '../../Web/src/demo/agent.ts';
import { RESERVE_MS, TEST_EMAIL, TEST_PASSWORD } from '../../Web/src/demo/lakeside.ts';
import { DEVICES, FLOW, IPHONE_ID, PIXEL_ID, SCREEN_NAMES, type Box, type ScreenName } from '../../Web/src/demo/screens.ts';
import { applyLandingMessage } from '../../Web/src/demo/start.ts';
import { requestedAppearance, requestedTab, requestedTheme, seededStorage } from '../../Web/src/demo/storage.ts';
import type { Orientation } from '../../Web/src/types.ts';

const here = dirname(fileURLToPath(import.meta.url));
const web = join(here, '../../Web/src');

// eslint-disable-next-line @typescript-eslint/no-explicit-any
const glue: any = await import('../../Web/src/pkg/tether_remote_wasm.js');
glue.initSync({ module: readFileSync(join(web, 'pkg/tether_remote_wasm_bg.wasm')) });

const ORIENTATIONS: Orientation[] = ['portrait', 'landscapeRight', 'portraitUpsideDown', 'landscapeLeft'];

// MARK: Helpers

/** Frames are drawn by a stand-in: Node has no canvas. */
const fakeRender = async () => new Uint8Array([0xff, 0xd8, 0xff, 0xd9]);

function makeHost(options: { agent?: boolean } = {}): DemoHost {
  return new DemoHost({ render: fakeRender, screenshot: fakeRender, agent: options.agent ?? false });
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Event = any;

function connect(host: DemoHost) {
  const events: Event[] = [];
  const session = host.connect((event) => events.push(event));
  let nextRequest = 1;
  return {
    events,
    session,
    send(message: Record<string, unknown>) { session.handle(message as { type: string }); },
    request(message: Record<string, unknown>): Event {
      const requestId = nextRequest++;
      session.handle({ ...message, requestId } as { type: string });
      return events.find((event) => event.type === 'reply' && event.requestId === requestId);
    },
    async requestAsync(message: Record<string, unknown>): Promise<Event> {
      const requestId = nextRequest++;
      session.handle({ ...message, requestId } as { type: string });
      for (let i = 0; i < 50; i++) {
        const reply = events.find((event) => event.type === 'reply' && event.requestId === requestId);
        if (reply) return reply;
        await new Promise((resolve) => setTimeout(resolve, 5));
      }
      return undefined;
    },
  };
}

function centre(box: Box): { x: number; y: number } {
  return { x: box[0] + box[2] / 2, y: box[1] + box[3] / 2 };
}

/** A tap as the page sends it: a touch that begins and ends at a point, in native coordinates. */
function tap(client: ReturnType<typeof connect>, deviceId: string, point: { x: number; y: number }) {
  const spec = DEVICES.find((device) => device.id === deviceId)!;
  const { width, height } = spec.portrait.size;
  const touch = { finger: 0, x: point.x / width, y: point.y / height };
  client.send({ type: 'touches', deviceId, touches: [{ ...touch, phase: 'began' }] });
  client.send({ type: 'touches', deviceId, touches: [{ ...touch, phase: 'ended' }] });
}

const iphonePlace = (place: keyof typeof DEVICES[0]['portrait']['places']) => centre(DEVICES[0].portrait.places[place]!);
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

// MARK: Geometry

test('the TypeScript geometry gives what the WebAssembly module gives', () => {
  for (const orientation of ORIENTATIONS) {
    assert.equal(geometry.quarterTurns(orientation), glue.quarterTurns(orientation), orientation);
    assert.equal(geometry.rotatedLeft(orientation), glue.rotatedLeft(orientation), orientation);
    assert.equal(geometry.rotatedRight(orientation), glue.rotatedRight(orientation), orientation);
    assert.deepEqual(geometry.uprightSize(402, 874, orientation), glue.uprightSize(402, 874, orientation));
    for (const [viewWidth, viewHeight] of [[300, 650], [650, 300], [500, 500], [0, 400]]) {
      for (const x of [-20, 0, 1, 37.5, 150, 299, 300, 320, 640]) {
        for (const y of [-5, 0, 12.25, 200, 324.5, 649, 650, 700]) {
          for (const clamped of [false, true]) {
            const ours = geometry.viewToNative(x, y, viewWidth, viewHeight, 402, 874, orientation, clamped);
            const theirs = glue.viewToNative(x, y, viewWidth, viewHeight, 402, 874, orientation, clamped);
            if (theirs === undefined || ours === undefined) {
              assert.equal(ours, theirs, `${orientation} ${viewWidth}×${viewHeight} (${x}, ${y}) ${clamped}`);
            } else {
              assert.ok(Math.abs(ours.x - theirs.x) < 1e-9 && Math.abs(ours.y - theirs.y) < 1e-9,
                `${orientation} ${viewWidth}×${viewHeight} (${x}, ${y}) ${clamped}: ${JSON.stringify(ours)} ${JSON.stringify(theirs)}`);
            }
          }
        }
      }
    }
  }
  for (const code of ['123456', '123 456', ' 12-34-56 ', 'abc', '', '١٢٣', '12345678901']) {
    assert.equal(geometry.normalizeCode(code), glue.normalizeCode(code), JSON.stringify(code));
  }
});

// MARK: Lakeside through touches

test('opens on the listing, with the iPhone listed first and both devices booted', () => {
  const host = makeHost();
  const client = connect(host);
  client.send({ type: 'subscribeDevices' });
  const devices = client.events.find((event) => event.type === 'devices').devices;
  assert.deepEqual(devices.map((device: Event) => [device.id, device.modelName, device.state]), [
    [IPHONE_ID, 'iPhone 17', 'booted'],
    [PIXEL_ID, 'Pixel 9', 'booted'],
  ]);
  for (const device of host.devices) assert.equal(device.app.state.screen, 'listing');
});

test('books Lakeside from touch messages: reserving, booked, the trip, back to Stays and the listing', async () => {
  const host = makeHost();
  const client = connect(host);
  const screens: ScreenName[] = [];
  host.onScreen(({ device, screen }) => { if (device.id === IPHONE_ID) screens.push(screen); });
  const iphone = host.iphone;

  // A tap where nothing reacts does nothing.
  const version = iphone.version;
  tap(client, IPHONE_ID, { x: 200, y: 300 });
  assert.equal(iphone.version, version);
  assert.equal(iphone.app.state.screen, 'listing');

  tap(client, IPHONE_ID, iphonePlace('reserve'));
  assert.equal(iphone.app.state.screen, 'reserving');
  await wait(RESERVE_MS + 150);
  assert.equal(iphone.app.state.screen, 'booked');

  // The booking is in the network capture, as Lakeside sent it.
  const list = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'network_requests', argumentsJson: '{}' });
  assert.equal(list.result.type, 'tool');
  assert.equal(list.result.isError, false);
  assert.match(list.result.text, /"method": ?"POST"/);
  assert.match(list.result.text, /\/bookings/);

  tap(client, IPHONE_ID, iphonePlace('viewTrip'));
  assert.equal(iphone.app.state.screen, 'trip');
  tap(client, IPHONE_ID, iphonePlace('back'));
  assert.equal(iphone.app.state.screen, 'stays');
  tap(client, IPHONE_ID, iphonePlace('stay'));
  assert.equal(iphone.app.state.screen, 'listing');

  // The heart saves the listing, and a second tap removes it.
  tap(client, IPHONE_ID, iphonePlace('heart'));
  assert.equal(iphone.app.state.favorite, true);
  tap(client, IPHONE_ID, iphonePlace('heart'));
  assert.equal(iphone.app.state.favorite, false);

  assert.deepEqual(screens, ['reserving', 'booked', 'trip', 'stays', 'listing']);
  for (const screen of screens) assert.ok(SCREEN_NAMES.includes(screen));
  host.agent.dispose();
});

test('a drag is not a tap, and a cancelled touch does nothing', () => {
  const host = makeHost();
  const client = connect(host);
  const { width, height } = DEVICES[0].portrait.size;
  const start = iphonePlace('reserve');
  client.send({ type: 'touches', deviceId: IPHONE_ID, touches: [{ finger: 0, phase: 'began', x: start.x / width, y: start.y / height }] });
  client.send({ type: 'touches', deviceId: IPHONE_ID, touches: [{ finger: 0, phase: 'ended', x: start.x / width, y: (start.y - 200) / height }] });
  assert.equal(host.iphone.app.state.screen, 'listing');
  client.send({ type: 'touches', deviceId: IPHONE_ID, touches: [{ finger: 0, phase: 'began', x: start.x / width, y: start.y / height }] });
  client.send({ type: 'touches', deviceId: IPHONE_ID, touches: [{ finger: 0, phase: 'cancelled', x: start.x / width, y: start.y / height }] });
  assert.equal(host.iphone.app.state.screen, 'listing');
});

test('signs in with the test account typed on the page’s keyboard, and refuses a wrong password', async () => {
  const host = makeHost();
  const client = connect(host);
  const iphone = host.iphone;
  tap(client, IPHONE_ID, iphonePlace('back'));
  tap(client, IPHONE_ID, iphonePlace('signOut'));
  assert.equal(iphone.app.state.screen, 'signin');

  tap(client, IPHONE_ID, iphonePlace('signIn'));
  assert.equal(iphone.app.state.error, 'empty');

  tap(client, IPHONE_ID, centre(DEVICES[0].portrait.errorPlaces!.email));
  assert.equal(iphone.app.state.focus, 'email');
  client.send({ type: 'text', deviceId: IPHONE_ID, text: TEST_EMAIL });
  client.send({ type: 'key', deviceId: IPHONE_ID, usage: 0x2B, modifiers: 0 });
  assert.equal(iphone.app.state.focus, 'password');
  client.send({ type: 'text', deviceId: IPHONE_ID, text: 'wrong' });
  client.send({ type: 'key', deviceId: IPHONE_ID, usage: 0x28, modifiers: 0 });
  assert.equal(iphone.app.state.error, 'wrong');

  tap(client, IPHONE_ID, centre(DEVICES[0].portrait.errorPlaces!.password));
  client.send({ type: 'key', deviceId: IPHONE_ID, usage: 0x2A, modifiers: 8 });
  client.send({ type: 'text', deviceId: IPHONE_ID, text: TEST_PASSWORD });
  assert.equal(iphone.app.state.password, TEST_PASSWORD);
  client.send({ type: 'key', deviceId: IPHONE_ID, usage: 0x28, modifiers: 0 });
  assert.equal(iphone.app.state.screen, 'signing-in');
  await wait(900);
  assert.equal(iphone.app.state.screen, 'listing');
});

// MARK: Replies

test('answers the page’s requests from demo data', async () => {
  const host = makeHost();
  const client = connect(host);

  const tools = client.request({ type: 'listTools' });
  assert.equal(tools.result.type, 'tools');
  for (const name of ['describe_ui', 'list_apps', 'read_logs', 'get_device_settings', 'network_requests']) {
    assert.ok(tools.result.tools.some((tool: Event) => tool.name === name), name);
  }

  const stream = client.request({ type: 'startStream', deviceId: IPHONE_ID, maxFps: 60, maxLongSide: 4000, codecs: ['h264', 'mjpeg'] });
  assert.equal(stream.result.type, 'streamStarted');
  assert.equal(stream.result.info.codec, 'mjpeg');
  assert.deepEqual([stream.result.info.pointWidth, stream.result.info.pointHeight], [402, 874]);
  await wait(20);
  assert.ok(client.events.some((event) => event.type === 'videoFrame' && event.streamId === stream.result.info.streamId));

  const apps = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'list_apps', argumentsJson: '{}' });
  assert.equal(JSON.parse(apps.result.text).apps[0].name, 'Lakeside');

  const logs = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'read_logs', argumentsJson: JSON.stringify({ last_seconds: 60, limit: 50 }) });
  assert.match(logs.result.text, /LakesideDemo\[\d+\] \(com\.example\.LakesideDemo\/app\) launch screen=start/);

  const tree = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'describe_ui', argumentsJson: '{}' });
  assert.match(tree.result.text, /"Reserve"/);

  const dark = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'set_device_setting', argumentsJson: JSON.stringify({ setting: 'appearance', value: 'dark' }) });
  assert.equal(dark.result.isError, false, dark.result.text);
  assert.equal(host.iphone.appearance, 'dark');

  const location = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'set_location', argumentsJson: JSON.stringify({ latitude: 46.69, longitude: 12.08 }) });
  assert.equal(location.result.isError, false);
  assert.deepEqual(host.iphone.location, { latitude: 46.69, longitude: 12.08 });

  const screenshot = await client.requestAsync({ type: 'screenshot', deviceId: IPHONE_ID });
  assert.equal(screenshot.result.type, 'screenshot');

  const turned = client.request({ type: 'setOrientation', deviceId: PIXEL_ID, orientation: 'landscapeLeft' });
  assert.equal(turned.result.type, 'done');
  assert.equal(host.device(PIXEL_ID)!.layout(), DEVICES[1].landscape);

  // The toolbar's Rotate Left asks for upside down next; the demo stands the device upright
  // instead, so repeated clicks never leave it stuck on its side.
  const upright = client.request({ type: 'setOrientation', deviceId: PIXEL_ID, orientation: 'portraitUpsideDown' });
  assert.equal(upright.result.type, 'done');
  assert.equal(host.device(PIXEL_ID)!.orientation, 'portrait');
  assert.equal(host.device(PIXEL_ID)!.layout(), DEVICES[1].portrait);
});

test('declines what the demo cannot do with a sentence, as a real host declines', () => {
  const host = makeHost();
  const client = connect(host);
  const declined = (message: Record<string, unknown>) => {
    const reply = client.request(message);
    assert.equal(reply.result.type, 'failed', JSON.stringify(message));
    assert.match(reply.result.message, /^[A-Z“"].+[.!]$/, reply.result.message);
    return reply.result;
  };
  assert.equal(declined({ type: 'shutdown', deviceId: IPHONE_ID }).code, 'unsupported');
  assert.equal(declined({ type: 'setOrientation', deviceId: IPHONE_ID, orientation: 'landscapeLeft' }).code, 'unsupported');
  assert.equal(declined({ type: 'setPosture', deviceId: IPHONE_ID, posture: 'closed' }).code, 'unsupported');
  assert.equal(declined({ type: 'startStream', deviceId: IPHONE_ID, codecs: ['h264'] }).code, 'unsupported');
  assert.equal(declined({ type: 'callTool', deviceId: IPHONE_ID, tool: 'erase_device', argumentsJson: '{}' }).code, 'failed');
  assert.equal(declined({ type: 'screenshot', deviceId: 'nope' }).code, 'deviceNotFound');

  const other = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'launch_app', argumentsJson: JSON.stringify({ bundle_id: 'com.apple.mobilesafari' }) });
  assert.equal(other.result.type, 'tool');
  assert.equal(other.result.isError, true);
  assert.match(other.result.text, /runs only Lakeside/);

  const textSize = client.request({ type: 'callTool', deviceId: IPHONE_ID, tool: 'set_device_setting', argumentsJson: JSON.stringify({ setting: 'text_size', value: 'large' }) });
  assert.equal(textSize.result.isError, true);
});

// MARK: The agent

/** Runs mocked timers forward, letting promises settle between steps. */
async function advance(t: TestContext, ms: number) {
  for (let spent = 0; spent < ms; spent += 50) {
    t.mock.timers.tick(50);
    for (let i = 0; i < 4; i++) await new Promise((resolve) => setImmediate(resolve));
  }
}

test('the agent books Lakeside on the iPhone in a loop, pauses for the visitor and comes back', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 1_765_000_000_000 });
  const host = makeHost({ agent: true });
  const client = connect(host);
  client.send({ type: 'subscribeAgents' });
  const first = client.events.find((event) => event.type === 'agents');
  assert.equal(first.replaces, true);
  assert.equal(first.server.agents, 1);

  const calls = () => {
    const finished = new Map<string, Event>();
    for (const event of client.events.filter((entry) => entry.type === 'agents')) {
      for (const activity of event.activity) if (activity.outcome !== 'running') finished.set(activity.id, activity);
    }
    return [...finished.values()];
  };

  await advance(t, FIRST_CALL_MS + 20_000);
  const summaries = calls().map((call) => `${call.tool}: ${call.summary}`);
  assert.deepEqual(summaries.slice(0, 7), [
    'describe_ui: Read UI tree',
    'tap: Tap "Reserve"',
    'wait_for: Wait for "You’re booked!"',
    'screenshot: Take screenshot',
    'tap: Tap "View trip"',
    'wait_for: Wait for "Your trip"',
    'tap: Tap "Done"',
  ]);
  assert.ok(calls().every((call) => call.outcome === 'succeeded' && call.deviceId === IPHONE_ID && !call.byThisClient));

  // The visitor taps: the agent stops at once and keeps away for 30 seconds.
  const before = calls().length;
  tap(client, IPHONE_ID, { x: 200, y: 300 });
  assert.equal(host.agent.driving, false);
  await advance(t, AGENT_PAUSE_MS - 1_000);
  assert.equal(calls().filter((call) => call.startedAtMs > Date.now() - AGENT_PAUSE_MS + 1_000).length, 0);
  await advance(t, 3_000);
  assert.ok(calls().length > before);
  assert.equal(host.agent.driving, true);

  // Stopped by the embedding page: nothing more.
  host.setRunning(false);
  const stopped = calls().length;
  await advance(t, 20_000);
  assert.equal(calls().length, stopped);
  host.agent.dispose();
});

test('with reduced motion there is no agent at work and the listing stays still', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 1_765_000_000_000 });
  const host = makeHost({ agent: false });
  const client = connect(host);
  client.send({ type: 'subscribeAgents' });
  await advance(t, 15_000);
  const events = client.events.filter((event) => event.type === 'agents');
  assert.equal(events[0].server.agents, 0);
  assert.ok(events.every((event) => event.activity.length === 0));
  assert.equal(host.iphone.app.state.screen, 'listing');
});

// MARK: The embedding page

test('follows the embedding page’s messages: running, and taps from another client', () => {
  const host = makeHost();
  let running: boolean | null = null;
  const apply = (data: unknown) => applyLandingMessage(host, data, (value) => { running = value; });

  assert.equal(apply({ source: 'tether-landing', running: false }), 'running');
  assert.equal(running, false);
  assert.equal(apply({ source: 'tether-landing', running: true }), 'running');
  assert.equal(running, true);

  const reserve = iphonePlace('reserve');
  // Ignored: another source, an unknown device, a point off the screen, a malformed point.
  assert.equal(apply({ source: 'someone-else', device: IPHONE_ID, tap: reserve }), null);
  assert.equal(apply({ source: 'tether-landing', device: '00000000-0000-0000-0000-00000000FFFF', tap: reserve }), null);
  assert.equal(apply({ source: 'tether-landing', device: IPHONE_ID, tap: { x: 403, y: 100 } }), null);
  assert.equal(apply({ source: 'tether-landing', device: IPHONE_ID, tap: { x: -1, y: 100 } }), null);
  assert.equal(apply({ source: 'tether-landing', device: IPHONE_ID, tap: { x: '10', y: 100 } }), null);
  assert.equal(apply(null), null);
  assert.equal(host.iphone.app.state.screen, 'listing');

  // A tap at Reserve, in points, as the iPhone app drawn on the landing page sends it.
  assert.equal(apply({ source: 'tether-landing', device: IPHONE_ID, tap: reserve }), 'tap');
  assert.equal(host.iphone.app.state.screen, 'reserving');
  assert.equal(host.agent.paused, false, 'no agent in this host');

  // The Pixel too, at its own points.
  const pixelHeart = centre(DEVICES[1].portrait.places.heart!);
  assert.equal(apply({ source: 'tether-landing', device: PIXEL_ID, tap: pixelHeart }), 'tap');
  assert.equal(host.device(PIXEL_ID)!.app.state.favorite, true);
  for (const device of host.devices) device.app.dispose();
});

test('a tap from the embedding page counts as the visitor’s input and pauses the agent', (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'Date'], now: 1_765_000_000_000 });
  const host = makeHost({ agent: true });
  applyLandingMessage(host, { source: 'tether-landing', device: IPHONE_ID, tap: { x: 10, y: 400 } }, () => {});
  assert.equal(host.agent.paused, true);
  host.agent.dispose();
});

test('stops sending frames while not running, and sends the screen again when it resumes', async () => {
  const host = makeHost();
  const client = connect(host);
  const stream = client.request({ type: 'startStream', deviceId: IPHONE_ID, maxFps: 60, maxLongSide: 1000, codecs: ['mjpeg'] });
  await wait(20);
  const frames = () => client.events.filter((event) => event.type === 'videoFrame').length;
  assert.equal(frames(), 1);
  host.setRunning(false);
  tap(client, IPHONE_ID, iphonePlace('heart'));
  await wait(100);
  assert.equal(frames(), 1);
  host.setRunning(true);
  await wait(100);
  assert.equal(frames(), 2);
  assert.ok(stream.result.info.height <= 1000);
});

test('a change of screen fades in at the display’s rate, while the new screen takes taps at once', async () => {
  const drawn: Array<{ screen: ScreenName; from?: ScreenName; progress?: number }> = [];
  const host = new DemoHost({
    render: async (view: View) => {
      drawn.push({ screen: view.state.screen, from: view.transition?.from.state.screen, progress: view.transition?.progress });
      return fakeRender();
    },
    screenshot: fakeRender,
    agent: false,
    transitions: true,
  });
  const screens: ScreenName[] = [];
  host.onScreen(({ device, screen }) => { if (device.id === IPHONE_ID) screens.push(screen); });
  const client = connect(host);
  client.request({ type: 'startStream', deviceId: IPHONE_ID, maxFps: 60, maxLongSide: 1000, codecs: ['mjpeg'] });
  await wait(30);
  drawn.length = 0;

  tap(client, IPHONE_ID, iphonePlace('back'));
  // The page hears of the new screen at once, and its controls work before the fade is done.
  assert.deepEqual(screens, ['stays']);
  await wait(40);
  assert.ok(drawn.some((frame) => frame.screen === 'stays' && frame.from === 'listing'), JSON.stringify(drawn));
  await wait(TRANSITION_MS + 120);
  const fade = drawn.filter((frame) => frame.from === 'listing');
  // About one frame every 16 ms for the fade, its progress rising, and a last frame without it.
  assert.ok(fade.length >= 6, `${fade.length} frames in the fade`);
  for (let index = 1; index < fade.length; index++) assert.ok(fade[index].progress! > fade[index - 1].progress!);
  assert.deepEqual(drawn.at(-1), { screen: 'stays', from: undefined, progress: undefined });

  tap(client, IPHONE_ID, centre(DEVICES[0].portrait.places.stay!));
  tap(client, IPHONE_ID, iphonePlace('back'));
  assert.deepEqual(screens, ['stays', 'listing', 'stays'], 'taps during a fade reach the new screen');
  await wait(TRANSITION_MS + 120);
  host.agent.dispose();
});

test('without fades (reduced motion) a change of screen is a single frame', async () => {
  const drawn: Array<View['transition']> = [];
  const host = new DemoHost({
    render: async (view: View) => { drawn.push(view.transition); return fakeRender(); },
    screenshot: fakeRender,
    agent: false,
    transitions: false,
  });
  const client = connect(host);
  client.request({ type: 'startStream', deviceId: IPHONE_ID, maxFps: 60, maxLongSide: 1000, codecs: ['mjpeg'] });
  await wait(30);
  tap(client, IPHONE_ID, iphonePlace('back'));
  await wait(TRANSITION_MS + 60);
  assert.deepEqual(drawn, [undefined, undefined]);
});

test('the demo client reports frames, and the latency from capture to screen, over the last second', () => {
  const host = makeHost();
  const client = new DemoClient(host);
  assert.equal(client.statistics(1, 0), undefined);
  const second = 1_000_000;
  // Ten frames shown 4 to 13 ms after their capture.
  for (let index = 0; index < 10; index++) {
    const shown = 10 * second + index * 16_000;
    client.frameDisplayed(1, shown - (4 + index) * 1000, 1000, shown);
  }
  const live = client.statistics(1, 10 * second + 200_000)!;
  assert.equal(live.fps, 10);
  assert.equal(live.bitrateBps, 80_000);
  assert.equal(live.latencyMedianMs, 8);
  assert.equal(live.latencyP95Ms, 13);
  // A still screen: no frames in the last second, and the last latency measured stays on show.
  const still = client.statistics(1, 20 * second)!;
  assert.equal(still.fps, 0);
  assert.equal(still.latencyMedianMs, 8);
  assert.equal(still.latencyP95Ms, 13);
  assert.equal(percentile([1, 2, 3, 4], 0.5), 2);
  host.agent.dispose();
});

test('every place a screen’s controls use is in each layout', () => {
  for (const device of DEVICES) {
    for (const layout of [device.portrait, device.landscape].filter(Boolean)) {
      for (const [screen, flow] of Object.entries(FLOW)) {
        for (const control of flow.controls) {
          assert.ok(layout!.places[control.place], `${device.name} ${screen} ${control.place}`);
        }
      }
    }
  }
});

// MARK: The page's own connection over the demo modules

test('the address seeds the page’s theme, the devices’ appearance and the inspector tab', () => {
  assert.equal(requestedTheme('?theme=dark&appearance=light'), 'dark');
  assert.equal(requestedAppearance('?theme=dark&appearance=light'), 'light');
  assert.equal(requestedAppearance('?theme=dark'), 'dark', 'without ?appearance the devices take the theme');
  assert.equal(requestedAppearance(''), null, 'without either they follow the visitor');
  assert.equal(requestedAppearance('?appearance=sepia'), null);
  assert.equal(requestedTab('?tab=agent'), 'agent');
  assert.equal(requestedTab('?tab=<b>'), null);

  const plain = seededStorage();
  assert.equal(plain.getItem('tether.remote.themeMode'), null);
  assert.equal(plain.getItem('tether.remote.toolsTab'), null);
  assert.equal(plain.getItem('tether.remote.toolsOpen'), null);
  assert.ok(plain.getItem('tether.remote.v1'), 'paired with the demo host');

  const agent = seededStorage({ theme: 'dark', tab: 'agent' });
  assert.equal(agent.getItem('tether.remote.themeMode'), 'dark');
  assert.equal(agent.getItem('tether.remote.toolsTab'), 'agent');
  assert.equal(agent.getItem('tether.remote.toolsOpen'), null, 'a tab opens with the inspector');

  const closed = seededStorage({ tab: 'none' });
  assert.equal(closed.getItem('tether.remote.toolsOpen'), 'false');
  assert.equal(closed.getItem('tether.remote.toolsTab'), null);
});

test('the page’s Connection, with the demo’s protocol and transport, connects and lists the devices', async () => {
  // As the demo build does: imports of lib/protocol.ts and lib/transport.ts from outside src/demo
  // get the demo's modules.
  const hooks = registerHooks({
    resolve(specifier, context, next) {
      const resolved = next(specifier, context);
      if (context.parentURL?.includes('/src/demo/')) return resolved;
      for (const name of ['protocol', 'transport']) {
        if (resolved.url.endsWith(`/src/lib/${name}.ts`)) {
          return { ...resolved, url: resolved.url.replace(`/src/lib/${name}.ts`, `/src/demo/${name}.ts`) };
        }
      }
      return resolved;
    },
  });
  // What start.ts reads of the page around it.
  const globals = globalThis as Record<string, unknown>;
  globals.window ??= globalThis;
  globals.document ??= { hidden: false, addEventListener() {} };
  globals.location ??= { search: '', origin: 'http://example.com', hash: '', protocol: 'http:', host: 'example.com' };
  try {
    const { demoHost } = await import('../../Web/src/demo/host.ts');
    demoHost({ render: fakeRender, screenshot: fakeRender, agent: false });
    const { Connection } = await import('../../Web/src/lib/connection.ts');
    const { Credentials } = await import('../../Web/src/lib/credentials.ts');
    const { loadProtocol } = await import('../../Web/src/lib/protocol.ts');
    const protocol = await loadProtocol();
    const connection = new Connection(protocol, new Credentials(protocol.generateIdentity, seededStorage()));
    const devices = new Promise<Event>((resolve) => connection.on('devices', resolve));
    connection.start(null);
    const event = await devices;
    assert.equal(connection.state.name, 'connected');
    assert.equal(connection.config?.hostName, 'Demo Mac');
    assert.equal(connection.protocolVersion, 7);
    assert.deepEqual(event.devices.map((device: Event) => device.modelName), ['iPhone 17', 'Pixel 9']);
    const reply = await connection.request((requestId) => ({ type: 'shutdown', requestId, deviceId: IPHONE_ID }))
      .then(() => 'answered', (error: Error) => error.message);
    assert.match(reply, /stays on/);
    connection.leave();
  } finally {
    hooks.deregister();
  }
});
