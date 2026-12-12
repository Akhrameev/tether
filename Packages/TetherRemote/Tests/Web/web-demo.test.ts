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
import { DemoHost, AGENT_PAUSE_MS, FOLD_MS, MIRROR_MAX_WIDTH, POSTURE_ANGLES, TRANSITION_MS, type MirrorFrame } from '../../Web/src/demo/host.ts';
import { DemoClient, percentile } from '../../Web/src/demo/client.ts';
import type { View } from '../../Web/src/demo/renderer.ts';
import { FIRST_CALL_MS } from '../../Web/src/demo/agent.ts';
import { RESERVE_MS, TEST_EMAIL, TEST_PASSWORD } from '../../Web/src/demo/lakeside.ts';
import { DEVICES, DUO_ID, FLOW, IPHONE_ID, PICTURE_SCALE, PIXEL_ID, SCREEN_NAMES, type Box, type ScreenName } from '../../Web/src/demo/screens.ts';
import { applyLandingMessage, frameMessage } from '../../Web/src/demo/start.ts';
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
    /** A request whose reply comes later, as a fold's at its end. */
    async requestAsync(message: Record<string, unknown>, timeout = 500): Promise<Event> {
      const requestId = nextRequest++;
      session.handle({ ...message, requestId } as { type: string });
      for (const started = Date.now(); Date.now() - started < timeout; await new Promise((resolve) => setTimeout(resolve, 2))) {
        const reply = events.find((event) => event.type === 'reply' && event.requestId === requestId);
        if (reply) return reply;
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

const PIXEL_SPEC = DEVICES.find((device) => device.id === PIXEL_ID)!;
const DUO_SPEC = DEVICES.find((device) => device.id === DUO_ID)!;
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

test('opens on the listing, with the iPhone listed first and every device booted', () => {
  const host = makeHost();
  const client = connect(host);
  client.send({ type: 'subscribeDevices' });
  const devices = client.events.find((event) => event.type === 'devices').devices;
  assert.deepEqual(devices.map((device: Event) => [device.id, device.modelName, device.state]), [
    [IPHONE_ID, 'iPhone 17', 'booted'],
    [DUO_ID, 'iPhone Duo', 'booted'],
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
  assert.equal(host.device(PIXEL_ID)!.layout(), PIXEL_SPEC.landscape);

  // The toolbar's Rotate Left asks for upside down next; the demo stands the device upright
  // instead, so repeated clicks never leave it stuck on its side.
  const upright = client.request({ type: 'setOrientation', deviceId: PIXEL_ID, orientation: 'portraitUpsideDown' });
  assert.equal(upright.result.type, 'done');
  assert.equal(host.device(PIXEL_ID)!.orientation, 'portrait');
  assert.equal(host.device(PIXEL_ID)!.layout(), PIXEL_SPEC.portrait);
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
  const pixelHeart = centre(PIXEL_SPEC.portrait.places.heart!);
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

// MARK: The iPhone Duo

/** A touch on a foldable's display, as the page sends it: by stream and display, in native coordinates. */
function foldTap(client: ReturnType<typeof connect>, streamId: number, displayRevision: number, layout: { size: { width: number; height: number } }, orientation: Orientation, point: { x: number; y: number }) {
  const native = geometry.uprightToNative({ x: point.x / layout.size.width, y: point.y / layout.size.height }, orientation);
  const touch = { finger: 0, x: native.x, y: native.y };
  client.send({ type: 'foldableTouches', streamId, displayRevision, touches: [{ ...touch, phase: 'began' }] });
  client.send({ type: 'foldableTouches', streamId, displayRevision, touches: [{ ...touch, phase: 'ended' }] });
}

test('the iPhone Duo folds between its inner and cover displays, running the same Lakeside on each', async () => {
  const host = makeHost();
  const client = connect(host);
  const duo = host.device(DUO_ID)!;
  const inner = DUO_SPEC.inner!;
  const cover = DUO_SPEC.portrait;

  // It opens flat, on its inner display: portrait natively, streamed a quarter turn round.
  const started = client.request({ type: 'startStream', deviceId: DUO_ID, maxFps: 60, maxLongSide: 4000, codecs: ['mjpeg'] });
  const info = started.result.info;
  assert.deepEqual([info.pointWidth, info.pointHeight, info.width, info.height, info.orientation], [669, 951, 669 * PICTURE_SCALE, 951 * PICTURE_SCALE, 'landscapeRight']);
  assert.equal(info.capabilities.rotation, false);
  assert.equal(client.events.some((event) => event.type === 'postureChanged'), false, 'the posture follows the first frame');
  await wait(20);
  const firstFrame = client.events.findIndex((event) => event.type === 'videoFrame');
  const posture = client.events.findIndex((event) => event.type === 'postureChanged');
  assert.ok(firstFrame >= 0 && posture > firstFrame);
  assert.deepEqual(client.events[posture], {
    type: 'postureChanged', streamId: info.streamId, posture: 'open', hingeAngle: 180,
    settable: ['closed', 'halfOpen', 'open'], angleSettable: true, displayRevision: 0,
  });

  // No 3D model: the page draws the Duo in 2D.
  client.send({ type: 'configureFoldableModel', streamId: info.streamId, enabled: true });
  assert.deepEqual(client.events.at(-1), { type: 'foldableModelUnavailable', streamId: info.streamId });

  // Touches on the inner display reach Lakeside's controls there; touches of another display do not.
  foldTap(client, info.streamId, 1, inner, 'landscapeRight', centre(inner.places.heart!));
  assert.equal(duo.app.state.favorite, false, 'a touch of a display no longer shown is dropped');
  foldTap(client, info.streamId, 0, inner, 'landscapeRight', centre(inner.places.heart!));
  assert.equal(duo.app.state.favorite, true);

  // Closing it switches to the cover display: its format first, then the posture, then a frame.
  const before = client.events.length;
  const closed = await client.requestAsync({ type: 'setPosture', deviceId: DUO_ID, target: { type: 'posture', posture: 'closed' } });
  assert.deepEqual(closed.result, { type: 'done' });
  await wait(20);
  const after = client.events.slice(before);
  const format = after.findIndex((event) => event.type === 'streamFormat');
  const closedPosture = after.findIndex((event) => event.type === 'postureChanged');
  const nextFrame = after.findIndex((event) => event.type === 'videoFrame');
  assert.ok(format >= 0 && format < closedPosture && closedPosture < nextFrame, after.map((event) => event.type).join(','));
  const coverInfo = after[format].info;
  assert.deepEqual([coverInfo.pointWidth, coverInfo.pointHeight, coverInfo.width, coverInfo.height, coverInfo.orientation], [466, 678, 466 * PICTURE_SCALE, 678 * PICTURE_SCALE, 'portrait']);
  assert.equal(after[closedPosture].posture, 'closed');
  assert.equal(after[closedPosture].hingeAngle, 0);
  assert.equal(after[closedPosture].displayRevision, 1);
  assert.equal(duo.layout(), cover);
  assert.deepEqual(host.screenSize(duo), { width: 466, height: 678 });

  // The same Lakeside, now on the cover: Reserve there books the stay.
  foldTap(client, info.streamId, 1, cover, 'portrait', centre(cover.places.reserve!));
  assert.equal(duo.app.state.screen, 'reserving');
  assert.equal(duo.app.state.favorite, true, 'the heart saved on the inner display is still saved');

  // Between 20° and 40° the display in use stays; past them it switches.
  await client.requestAsync({ type: 'setPosture', deviceId: DUO_ID, target: { type: 'hingeAngle', degrees: 30 } });
  assert.equal(duo.display, 'cover');
  assert.equal(duo.posture, 'halfOpen');
  await client.requestAsync({ type: 'setPosture', deviceId: DUO_ID, target: { type: 'hingeAngle', degrees: 45 } });
  assert.equal(duo.display, 'inner');
  assert.equal(duo.displayRevision, 2);
  await client.requestAsync({ type: 'setPosture', deviceId: DUO_ID, target: { type: 'hingeAngle', degrees: 30 } });
  assert.equal(duo.display, 'inner');
  assert.equal(client.events.filter((event) => event.type === 'streamFormat').length, 2);

  // A parent's tap reaches the display in use, in its points.
  await client.requestAsync({ type: 'setPosture', deviceId: DUO_ID, target: { type: 'posture', posture: 'open' } });
  assert.equal(host.tapFromParent(DUO_ID, 940, 600), true);
  assert.equal(host.tapFromParent(DUO_ID, 960, 600), false, 'off the inner display');

  // The other devices do not fold.
  const refused = await client.requestAsync({ type: 'setPosture', deviceId: PIXEL_ID, target: { type: 'posture', posture: 'closed' } });
  assert.equal(refused.result.type, 'failed');
  assert.equal(refused.result.code, 'unsupported');
  client.session.close();
  for (const device of host.devices) device.app.dispose();
});

test('the Duo’s hinge moves as a hand moves it, and a newer fold takes over', async () => {
  const host = new DemoHost({ render: fakeRender, screenshot: fakeRender, agent: false, transitions: true });
  const client = connect(host);
  const duo = host.device(DUO_ID)!;
  client.request({ type: 'startStream', deviceId: DUO_ID, maxFps: 60, maxLongSide: 4000, codecs: ['mjpeg'] });
  await wait(20);
  const start = performance.now();
  let first: Event;
  const firstDone = client.requestAsync({ type: 'setPosture', deviceId: DUO_ID, target: { type: 'posture', posture: 'closed' } }, 2000).then((reply) => { first = reply; });
  await wait(FOLD_MS / 4);
  const angles = client.events.filter((event) => event.type === 'postureChanged').map((event) => event.hingeAngle);
  assert.ok(angles.length >= 3, `the hinge reports on the way: ${angles.join(', ')}`);
  assert.ok(duo.hingeAngle < 180 && duo.hingeAngle > 0);
  // A newer fold (the slider moved back) answers the earlier one and goes on from where it got to.
  const second = await client.requestAsync({ type: 'setPosture', deviceId: DUO_ID, target: { type: 'hingeAngle', degrees: POSTURE_ANGLES.halfOpen } }, 2000);
  await firstDone;
  assert.deepEqual(first.result, { type: 'done' });
  assert.deepEqual(second.result, { type: 'done' });
  assert.equal(duo.hingeAngle, 130);
  assert.equal(duo.display, 'inner');
  assert.ok(performance.now() - start < FOLD_MS * 1.5);
  const reported = client.events.filter((event) => event.type === 'postureChanged').map((event) => event.hingeAngle);
  assert.equal(reported.at(-1), 130);
  assert.equal(client.events.filter((event) => event.type === 'streamFormat').length, 0, 'it never got to the cover display');
  client.session.close();
  for (const device of host.devices) device.app.dispose();
});

// MARK: Copies of a screen

/** A host whose pictures for copies are plain records of what was drawn. */
function copyingHost(options: { transitions?: boolean } = {}) {
  const drawn: Array<{ screen: string; width: number; height: number; fading: boolean }> = [];
  const host = new DemoHost({
    render: fakeRender, screenshot: fakeRender, agent: false, transitions: options.transitions ?? false,
    picture: async (view: View, width: number, height: number) => {
      const picture = { screen: view.state.screen, width, height, fading: Boolean(view.transition) };
      drawn.push(picture);
      return picture;
    },
  });
  const posted: Array<ReturnType<typeof frameMessage>> = [];
  const apply = (data: unknown) => applyLandingMessage(host, data, (running) => host.setRunning(running),
    (frame: MirrorFrame) => posted.push(frameMessage(frame)));
  return { host, drawn, posted, apply };
}

test('the embedding page can copy one device’s screen: at once, on every change, and no more', async () => {
  const { host, posted, apply } = copyingHost();
  assert.equal(apply({ source: 'tether-landing', mirror: IPHONE_ID }), 'mirror');
  await wait(10);
  assert.equal(posted.length, 1, 'one picture at once');
  assert.deepEqual(posted[0], {
    source: 'tether-demo', device: IPHONE_ID, points: { width: 402, height: 874 },
    frame: { screen: 'listing', width: 804, height: 1748, fading: false },
  });
  await wait(100);
  assert.equal(posted.length, 1, 'nothing while the screen is still');

  // A change, whichever client made it, sends the new picture; the spinner turns at 15 a second.
  tap(connect(host), IPHONE_ID, iphonePlace('reserve'));
  await wait(330);
  const reserving = posted.filter((message) => (message.frame as { screen: string }).screen === 'reserving').length;
  assert.ok(reserving >= 3 && reserving <= 7, `the spinner: ${reserving} pictures in a third of a second`);

  // A copy of the Pixel replaces the iPhone's: its own picture, its own points.
  posted.length = 0;
  assert.equal(apply({ source: 'tether-landing', mirror: PIXEL_ID, width: 260 }), 'mirror');
  await wait(10);
  assert.equal(posted.length, 1);
  assert.equal(posted[0].device, PIXEL_ID);
  assert.deepEqual(posted[0].points, { width: 393, height: 851 });
  assert.deepEqual([(posted[0].frame as { width: number }).width, (posted[0].frame as { height: number }).height], [260, 563]);
  host.device(IPHONE_ID)!.app.tap(DEVICES[0].portrait, ...Object.values(iphonePlace('heart')) as [number, number]);
  await wait(30);
  assert.ok(posted.every((message) => message.device === PIXEL_ID), 'the iPhone is no longer copied');

  // Unknown devices are ignored and the copy goes on; null ends it.
  assert.equal(apply({ source: 'tether-landing', mirror: '00000000-0000-0000-0000-00000000FFFF' }), null);
  assert.equal(host.mirrored?.spec.id, PIXEL_ID);
  assert.equal(apply({ source: 'tether-landing', mirror: null }), 'mirror');
  assert.equal(host.mirrored, null);
  const before = posted.length;
  host.device(PIXEL_ID)!.app.tap(PIXEL_SPEC.portrait, ...Object.values(centre(PIXEL_SPEC.portrait.places.heart!)) as [number, number]);
  await wait(30);
  assert.equal(posted.length, before);
  for (const device of host.devices) device.app.dispose();
});

test('a copy of a screen sends nothing while the demo is stopped, and the picture as it is on resuming', async () => {
  const { host, posted, apply } = copyingHost();
  apply({ source: 'tether-landing', running: false });
  apply({ source: 'tether-landing', mirror: DUO_ID });
  await wait(20);
  assert.equal(posted.length, 0, 'nothing while stopped');
  host.device(DUO_ID)!.app.tap(DUO_SPEC.inner!, ...Object.values(centre(DUO_SPEC.inner!.places.heart!)) as [number, number]);
  await wait(20);
  assert.equal(posted.length, 0);
  apply({ source: 'tether-landing', running: true });
  await wait(20);
  assert.equal(posted.length, 1);
  // The Duo's inner display, upright as it is held, no wider than a copy needs.
  assert.deepEqual(posted[0].points, { width: 951, height: 669 });
  assert.equal(MIRROR_MAX_WIDTH, 1240);
  assert.deepEqual(posted[0].frame, { screen: 'listing', width: MIRROR_MAX_WIDTH, height: 872, fading: false });
  // Without a way to make pictures (no createImageBitmap), nothing is copied.
  assert.equal(applyLandingMessage(host, { source: 'tether-landing', mirror: IPHONE_ID }, () => {}), null);
  assert.equal(host.mirrored?.spec.id, DUO_ID);
  host.mirror(null);
  for (const device of host.devices) device.app.dispose();
});

test('a copy of a screen fades with the streams, at most 30 pictures a second', async () => {
  const { host, drawn, apply } = copyingHost({ transitions: true });
  apply({ source: 'tether-landing', mirror: IPHONE_ID });
  await wait(20);
  tap(connect(host), IPHONE_ID, iphonePlace('back'));
  await wait(TRANSITION_MS + 120);
  const fading = drawn.filter((picture) => picture.fading).length;
  assert.ok(fading >= 3 && fading <= Math.ceil(TRANSITION_MS / (1000 / 30)) + 1, `${fading} pictures of the fade`);
  assert.deepEqual(drawn.at(-1), { screen: 'stays', width: 804, height: 1748, fading: false });
  host.mirror(null);
  for (const device of host.devices) device.app.dispose();
});

test('every place a screen’s controls use is in each layout', () => {
  for (const device of DEVICES) {
    for (const layout of [device.portrait, device.landscape, device.inner].filter(Boolean)) {
      for (const [screen, flow] of Object.entries(FLOW)) {
        for (const control of flow.controls) {
          // Lakeside has Check in on Apple devices only.
          const expected = control.place !== 'checkIn' || device.platform === 'ios';
          assert.equal(Boolean(layout!.places[control.place]), expected, `${device.name} ${screen} ${control.place}`);
        }
      }
    }
  }
});

/** The size in pixels a WebP file's header gives. */
function webpSize(file: string): { width: number; height: number } {
  const data = readFileSync(file);
  assert.equal(data.toString('ascii', 0, 4), 'RIFF');
  assert.equal(data.toString('ascii', 8, 12), 'WEBP');
  const chunk = data.toString('ascii', 12, 16);
  if (chunk === 'VP8 ') return { width: data.readUInt16LE(26) & 0x3fff, height: data.readUInt16LE(28) & 0x3fff };
  if (chunk === 'VP8L') {
    const bits = data.readUInt32LE(21);
    return { width: (bits & 0x3fff) + 1, height: ((bits >> 14) & 0x3fff) + 1 };
  }
  assert.equal(chunk, 'VP8X');
  return { width: data.readUIntLE(24, 3) + 1, height: data.readUIntLE(27, 3) + 1 };
}

test('every screen’s picture is in the build, at the pictures’ pixels per point', () => {
  let count = 0;
  for (const device of DEVICES) {
    for (const layout of [device.portrait, device.landscape, device.inner].filter(Boolean)) {
      for (const pictures of Object.values(layout!.pictures)) {
        for (const url of Object.values(pictures)) {
          if (!url) continue;
          count += 1;
          assert.equal(url.protocol, 'file:', 'under Node the pictures are files beside the module');
          assert.deepEqual(webpSize(fileURLToPath(url)), {
            width: layout!.size.width * PICTURE_SCALE, height: layout!.size.height * PICTURE_SCALE,
          }, url.pathname);
        }
      }
    }
  }
  assert.equal(count, 56);
});

/** The elements `describe_ui` lists on a device's current screen, by identifier or label. */
function elements(client: ReturnType<typeof connect>, deviceId: string): Map<string, Event> {
  const reply = client.request({ type: 'callTool', deviceId, tool: 'describe_ui', argumentsJson: '{}' });
  assert.equal(reply.result.isError, false, reply.result.text);
  const tree = JSON.parse(reply.result.text);
  const found = new Map<string, Event>();
  const visit = (element: Event) => {
    found.set(element.identifier ?? element.label, element);
    for (const child of element.children ?? []) visit(child);
  };
  visit(tree.root ?? tree);
  return found;
}

test('the rows Lakeside shows on Stays and the trip are listed where they are, and a tap on them does nothing yet', async () => {
  const host = makeHost();
  const client = connect(host);
  const iphone = host.iphone;
  const layout = DEVICES[0].portrait;

  tap(client, IPHONE_ID, iphonePlace('back'));
  assert.equal(iphone.app.state.screen, 'stays');
  let found = elements(client, IPHONE_ID);
  assert.deepEqual(found.get('check_in')?.frame, { x: 16, y: 326, width: 370, height: 54 });
  assert.equal(found.get('check_in')?.label, 'Check in');
  assert.equal(found.get('house_rules')?.label, 'House rules');
  const version = iphone.version;
  tap(client, IPHONE_ID, centre(layout.places.checkIn!));
  tap(client, IPHONE_ID, centre(layout.places.houseRules!));
  assert.equal(iphone.app.state.screen, 'stays');
  assert.equal(iphone.version, version);

  tap(client, IPHONE_ID, iphonePlace('stay'));
  tap(client, IPHONE_ID, iphonePlace('reserve'));
  await wait(RESERVE_MS + 150);
  tap(client, IPHONE_ID, iphonePlace('viewTrip'));
  assert.equal(iphone.app.state.screen, 'trip');
  found = elements(client, IPHONE_ID);
  assert.equal(found.get('trip_reminder')?.label, 'Remind me');
  assert.equal(found.get('trip_distance')?.label, 'Show distance');
  tap(client, IPHONE_ID, centre(layout.places.remindMe!));
  tap(client, IPHONE_ID, centre(layout.places.showDistance!));
  assert.equal(iphone.app.state.screen, 'trip');

  // The Pixel has House rules and no Check in.
  tap(client, PIXEL_ID, centre(PIXEL_SPEC.portrait.places.back!));
  assert.equal(host.device(PIXEL_ID)!.app.state.screen, 'stays');
  found = elements(client, PIXEL_ID);
  assert.ok(found.has('house_rules'));
  assert.equal(found.has('check_in'), false);
  for (const device of host.devices) device.app.dispose();
});

test('the heart says whether the listing is saved, and the sign-in title moves up for its error', () => {
  const host = makeHost();
  const client = connect(host);
  let heart = elements(client, IPHONE_ID).get('save_favorite');
  assert.deepEqual([heart.label, heart.value, heart.traits], ['Save to favorites', 'Not saved', ['button']]);
  tap(client, IPHONE_ID, iphonePlace('heart'));
  heart = elements(client, IPHONE_ID).get('save_favorite');
  assert.deepEqual([heart.value, heart.traits], ['Saved', ['button', 'selected']]);
  // TalkBack has the selected state only.
  const pixelHeart = elements(client, PIXEL_ID).get('save_favorite');
  assert.equal(pixelHeart.value, undefined);

  tap(client, IPHONE_ID, iphonePlace('back'));
  assert.match(elements(client, IPHONE_ID).get('stay_lakeside_cabin').label, /, Saved$/);
  tap(client, IPHONE_ID, iphonePlace('signOut'));
  const title = () => elements(client, IPHONE_ID).get('sign_in_title');
  assert.deepEqual(title()?.frame, { x: 20, y: 590, width: 180, height: 38 });
  tap(client, IPHONE_ID, iphonePlace('signIn'));
  assert.equal(host.iphone.app.state.error, 'empty');
  assert.deepEqual(title()?.frame, { x: 20, y: 559, width: 180, height: 37 });
  for (const device of host.devices) device.app.dispose();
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
    assert.deepEqual(event.devices.map((device: Event) => device.modelName), ['iPhone 17', 'iPhone Duo', 'Pixel 9']);
    const reply = await connection.request((requestId) => ({ type: 'shutdown', requestId, deviceId: IPHONE_ID }))
      .then(() => 'answered', (error: Error) => error.message);
    assert.match(reply, /stays on/);
    connection.leave();
  } finally {
    hooks.deregister();
  }
});
