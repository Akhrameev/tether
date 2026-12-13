// The tools the demo host offers the page, answered from the demo devices' state in the JSON
// shapes Tether's core gives (the same as the Swift demo host's DemoToolRunner). A tool that is
// not offered is one whose control the page does not show; a tool that cannot do what is asked
// answers with an error a visitor can read, as a real device would.

import { FLOW, PRESSED, TEXTS, type Appearance, type Box, type DeviceSpec, type Layout, type PlaceName } from './screens.ts';
import { placeOf, type AppState, type LakesideApp } from './lakeside.ts';
import { json, type NetworkCapture, type ToolOutput } from './network.ts';

export const TOOLS: ReadonlyArray<{ name: string; title: string }> = [
  { name: 'describe_ui', title: 'Describe the screen' },
  { name: 'accessibility_audit', title: 'Audit accessibility' },
  { name: 'list_apps', title: 'List apps' },
  { name: 'get_foreground_app', title: 'Foreground app' },
  { name: 'launch_app', title: 'Launch an app' },
  { name: 'read_logs', title: 'Read the log' },
  { name: 'list_crash_reports', title: 'List crash reports' },
  { name: 'get_device_settings', title: 'Read device settings' },
  { name: 'set_device_setting', title: 'Change a device setting' },
  { name: 'set_location', title: 'Set location' },
  { name: 'clear_location', title: 'Clear location' },
  { name: 'network_status', title: 'Check network capture' },
  { name: 'network_requests', title: 'List network requests' },
  { name: 'network_request', title: 'Read a network request' },
  { name: 'network_start', title: 'Start network capture' },
  { name: 'network_stop', title: 'Stop network capture' },
  { name: 'network_clear', title: 'Clear network requests' },
  { name: 'network_set_conditions', title: 'Set network conditions' },
];

export type LogLevel = 'debug' | 'info' | 'notice' | 'error' | 'fault';

export interface LogLine {
  time: number;
  level: LogLevel;
  process: string;
  pid: number;
  subsystem?: string;
  message: string;
}

/** What the tools read and change on a device. */
export interface ToolDevice {
  readonly spec: DeviceSpec;
  readonly app: LakesideApp;
  readonly network: NetworkCapture;
  readonly logs: LogLine[];
  readonly settings: Record<string, unknown>;
  location: { latitude: number; longitude: number } | null;
  /** The layout drawn now, for the screen's elements. */
  layout(): Layout;
  readonly appearance: Appearance;
  /** Changes the appearance; returns why it cannot, or null. */
  setAppearance(appearance: Appearance): string | null;
}

const EMULATOR_ONLY = 'Only an Android emulator has an emulated battery, network link and cellular radio.';
const TEXT_SIZE = 'The demo has Lakeside’s screens at the default text size only.';

const CHOICES: Record<string, string[]> = {
  appearance: ['light', 'dark'],
  text_size: ['extra-small', 'small', 'medium', 'large', 'extra-large', 'extra-extra-large',
    'extra-extra-extra-large', 'accessibility-medium', 'accessibility-large', 'accessibility-extra-large',
    'accessibility-extra-extra-large', 'accessibility-extra-extra-extra-large'],
  volume: [],
  battery_level: [],
  charger: ['none', 'ac'],
  battery_status: ['unknown', 'charging', 'discharging', 'not-charging', 'full'],
  battery_health: ['good', 'overheat', 'dead', 'overvoltage', 'failure'],
  network_speed: ['gsm', 'hscsd', 'gprs', 'umts', 'edge', 'hsdpa', 'lte', 'evdo', 'full'],
  network_latency: ['none', 'umts', 'edge', 'gsm'],
  cellular_data: ['home', 'roaming', 'searching', 'denied', 'off'],
  cellular_voice: ['home', 'roaming', 'searching', 'denied', 'off'],
  signal_strength: [],
};

const SPEEDS: Record<string, [number, number]> = {
  gsm: [14.4, 14.4], hscsd: [14.4, 57.6], gprs: [28.8, 57.6], umts: [384, 384], edge: [473.6, 473.6],
  hsdpa: [5760, 13980], lte: [58000, 173000], evdo: [75000, 280000], full: [0, 0],
};
const LATENCIES: Record<string, [number, number]> = { none: [0, 0], umts: [35, 200], edge: [80, 400], gsm: [150, 550] };

/** A device's settings as they start. */
export function initialSettings(spec: DeviceSpec): Record<string, unknown> {
  const android = spec.platform === 'android';
  return {
    text_size: 'large',
    volume: 0.5,
    battery_level: android ? 100 : null,
    charger: android ? 'ac' : null,
    battery_status: android ? 'charging' : null,
    battery_health: android ? 'good' : null,
    network_speed: android ? { preset: 'full', upload_kbps: 0, download_kbps: 0 } : null,
    network_latency: android ? { preset: 'none', minimum_ms: 0, maximum_ms: 0 } : null,
    cellular_data: android ? 'home' : null,
    cellular_voice: android ? 'home' : null,
    signal_strength: android ? 4 : null,
  };
}

function unsupportedReason(spec: DeviceSpec, setting: string): string | null {
  if (setting === 'text_size') return TEXT_SIZE;
  if (spec.platform === 'android') return null;
  return ['appearance', 'volume', 'location'].includes(setting) ? null : EMULATOR_ONLY;
}

function readSettings(device: ToolDevice): string {
  const settings: Record<string, unknown> = {
    location: {
      value: device.location, supported: true, reason: null, choices: [],
    },
  };
  for (const name of Object.keys(CHOICES)) {
    const reason = unsupportedReason(device.spec, name);
    settings[name] = {
      value: name === 'appearance' ? device.appearance : device.settings[name] ?? null,
      supported: reason === null,
      reason,
      choices: CHOICES[name],
    };
  }
  return json({ settings, liquidGlassTintOnly: false, readError: null });
}

function pair(text: string): [number, number] | null {
  const parts = text.split(':');
  if (parts.length !== 2) return null;
  const [a, b] = parts.map(Number);
  return Number.isFinite(a) && Number.isFinite(b) ? [a, b] : null;
}

function setSetting(device: ToolDevice, args: Record<string, unknown>): ToolOutput {
  const name = typeof args.setting === 'string' ? args.setting : '';
  if (!(name in CHOICES)) {
    return { text: `set_device_setting: the demo changes ${Object.keys(CHOICES).join(', ')}.`, isError: true };
  }
  const reason = unsupportedReason(device.spec, name);
  if (reason) return { text: `set_device_setting: ${reason}`, isError: true };
  const raw = args.value;
  const text = typeof raw === 'string' ? raw.trim().toLowerCase() : null;
  const number = typeof raw === 'number' ? raw : text !== null && text !== '' ? Number(text) : Number.NaN;
  const invalid = (): ToolOutput => ({
    text: `set_device_setting: ${name} cannot be ${raw === undefined || raw === null ? 'empty' : String(raw)}.`,
    isError: true,
  });
  let value: unknown;
  switch (name) {
    case 'appearance': {
      if (text !== 'light' && text !== 'dark') return invalid();
      const refusal = device.setAppearance(text);
      if (refusal) return { text: `set_device_setting: ${refusal}`, isError: true };
      return { text: 'Changed appearance.' };
    }
    case 'volume':
      if (!(number >= 0 && number <= 1)) return invalid();
      value = number;
      break;
    case 'battery_level':
      if (!(Number.isInteger(number) && number >= 0 && number <= 100)) return invalid();
      value = number;
      break;
    case 'signal_strength':
      if (!(Number.isInteger(number) && number >= 0 && number <= 4)) return invalid();
      value = number;
      break;
    case 'network_speed': {
      const speed = text && SPEEDS[text] ? SPEEDS[text] : text ? pair(text) : Number.isFinite(number) ? [number, number] : null;
      if (!speed || speed[0] < 0 || speed[1] < 0) return invalid();
      const preset = Object.entries(SPEEDS).find(([, entry]) => entry[0] === speed[0] && entry[1] === speed[1])?.[0] ?? null;
      value = { preset, upload_kbps: speed[0], download_kbps: speed[1] };
      break;
    }
    case 'network_latency': {
      const latency = text && LATENCIES[text] ? LATENCIES[text] : text ? pair(text) : Number.isInteger(number) ? [number, number] : null;
      if (!latency || latency[0] < 0 || latency[1] < latency[0]) return invalid();
      const preset = Object.entries(LATENCIES).find(([, entry]) => entry[0] === latency[0] && entry[1] === latency[1])?.[0] ?? null;
      value = { preset, minimum_ms: latency[0], maximum_ms: latency[1] };
      break;
    }
    default:
      if (!text || !CHOICES[name].includes(text)) return invalid();
      value = text;
  }
  device.settings[name] = value;
  return { text: `Changed ${name}.` };
}

/** A number without a needless ".0", at most six decimals. */
function number(value: number): string {
  const text = value.toFixed(6).replace(/\.?0+$/, '');
  return text === '-0' ? '0' : text;
}

interface Element {
  role: string;
  label?: string;
  value?: string;
  identifier?: string;
  frame: { x: number; y: number; width: number; height: number };
  enabled: boolean;
  traits: string[];
  children: Element[];
}

const frame = (box: Box) => ({ x: box[0], y: box[1], width: box[2], height: box[3] });

/** Whether a control shows pressed: a row of Your trip, or House rules' button once agreed to. */
function pressed(place: PlaceName, state: AppState): boolean {
  if (place === 'remindMe') return state.reminder;
  if (place === 'showDistance') return state.locationAllowed;
  if (place === 'agree') return state.rulesAgreed;
  return false;
}

/** The screen's elements, as a simulator's accessibility tree lists them. */
export function uiTree(device: ToolDevice): { screen: { width: number; height: number }; root: Element } {
  const layout = device.layout();
  const state = device.app.state;
  const flow = FLOW[state.screen];
  const children: Element[] = [];
  const ios = device.spec.platform === 'ios';
  for (const listed of flow.texts) {
    // House rules' status line thanks the visitor once agreed to.
    const name = listed === 'rulesStatus' && state.rulesAgreed ? 'rulesThanks' : listed;
    // The sign-in form's title moves up for its error line.
    const box = (state.error ? layout.errorTexts?.[name] : undefined) ?? layout.texts[name];
    if (!box) continue;
    const text = TEXTS[name];
    children.push({
      role: text.role ?? 'StaticText', label: (ios ? undefined : text.androidLabel) ?? text.label, identifier: text.identifier, frame: frame(box), enabled: true,
      traits: text.heading ? ['header'] : [], children: [],
    });
  }
  for (const control of flow.controls) {
    const box = placeOf(layout, state, control.place);
    if (!box) continue;
    let label = (ios ? undefined : control.androidLabel) ?? control.label;
    let value: string | undefined;
    let enabled = true;
    const traits: string[] = control.role === 'Button' ? ['button'] : [];
    const after = PRESSED[control.place];
    if (after && pressed(control.place, state)) {
      label = after.label;
      enabled = after.enabled;
      if (!enabled) traits.push('notEnabled');
    }
    if (control.place === 'heart') {
      // Lakeside says whether the listing is saved as the button's value on iOS; TalkBack has
      // only the selected state.
      if (ios) value = state.favorite ? 'Saved' : 'Not saved';
      if (state.favorite) traits.push('selected');
    }
    if (control.place === 'stay' && ios && state.favorite) label += ', Saved';
    if (control.place === 'email') value = state.email || undefined;
    if (control.place === 'password') value = state.password ? '•'.repeat(state.password.length) : undefined;
    children.push({
      role: control.role, label, value, identifier: control.identifier, frame: frame(box), enabled,
      traits, children: [],
    });
  }
  if (state.screen === 'reserving' && layout.places.reserve) {
    children.push({
      role: 'Button', label: 'Reserving…', identifier: 'reserve', frame: frame(layout.places.reserve),
      enabled: false, traits: ['button', 'notEnabled'], children: [],
    });
  }
  if (state.screen === 'signing-in' && layout.places.signIn) {
    children.push({
      role: 'Button', label: 'Signing in…', identifier: 'sign_in', frame: frame(layout.places.signIn),
      enabled: false, traits: ['button', 'notEnabled'], children: [],
    });
  }
  children.sort((a, b) => a.frame.y - b.frame.y || a.frame.x - b.frame.x);
  const { width, height } = layout.size;
  return {
    screen: { width, height },
    root: {
      role: 'Application', label: 'Lakeside', frame: { x: 0, y: 0, width, height }, enabled: true, traits: [], children,
    },
  };
}

function readingOrder(device: ToolDevice): Record<string, unknown> {
  const tree = uiTree(device);
  return {
    screen: tree.screen,
    reader: device.spec.platform === 'android' ? 'TalkBack' : 'VoiceOver',
    stops: tree.root.children.map((element) => {
      const heading = element.traits.includes('header');
      const kind = heading ? 'Heading' : element.role === 'StaticText' ? null : element.role;
      return {
        announcement: [element.label, element.value, kind].filter(Boolean).join(', '),
        label: element.label ?? null,
        value: element.value ?? null,
        hint: null,
        traits: kind ? [kind] : [],
        heading,
        frame: element.frame,
        activation_point: { x: element.frame.x + element.frame.width / 2, y: element.frame.y + element.frame.height / 2 },
      };
    }),
    omitted: 0,
  };
}

const LEVELS: LogLevel[] = ['debug', 'info', 'notice', 'error', 'fault'];

export function formatLogLine(line: LogLine): string {
  return `${new Date(line.time).toISOString()} ${line.level} ${line.process}[${line.pid}]`
    + (line.subsystem ? ` (${line.subsystem})` : '') + ` ${line.message}`;
}

function readLogs(device: ToolDevice, args: Record<string, unknown>, now: number): string {
  const seconds = typeof args.last_seconds === 'number' && args.last_seconds > 0 ? args.last_seconds : 60;
  const limit = typeof args.limit === 'number' && args.limit > 0 ? Math.floor(args.limit) : 200;
  const level = typeof args.level === 'string' ? LEVELS.indexOf(args.level === 'default' ? 'notice' : args.level as LogLevel) : -1;
  const text = typeof args.text === 'string' ? args.text.toLowerCase() : null;
  const lines = device.logs
    .filter((line) => line.time >= now - seconds * 1000)
    .filter((line) => level < 0 || LEVELS.indexOf(line.level) >= level)
    .map(formatLogLine)
    .filter((line) => !text || line.toLowerCase().includes(text))
    .slice(-limit);
  return lines.length ? lines.join('\n') : `No log lines match in the last ${Math.round(seconds)} seconds.`;
}

function apps(device: ToolDevice, args: Record<string, unknown>): string {
  const ios = device.spec.platform === 'ios';
  const list = [
    { name: 'Lakeside', bundleId: device.spec.bundleId, version: '1.0', system: false, developer: true, removable: true, running: true },
  ];
  if (args.include_system === true) {
    list.push(...(ios
      ? [
        { name: 'Safari', bundleId: 'com.apple.mobilesafari', version: device.spec.osVersion, system: true, developer: false, removable: false, running: false },
        { name: 'Settings', bundleId: 'com.apple.Preferences', version: device.spec.osVersion, system: true, developer: false, removable: false, running: false },
      ]
      : [
        { name: 'Chrome', bundleId: 'com.android.chrome', version: '131.0', system: true, developer: false, removable: false, running: false },
        { name: 'Settings', bundleId: 'com.android.settings', version: device.spec.osVersion, system: true, developer: false, removable: false, running: false },
      ]));
  }
  return json({ apps: list });
}

/** Answers one tool call. */
export function callTool(device: ToolDevice, tool: string, args: Record<string, unknown>, now = Date.now()): ToolOutput {
  if (tool.startsWith('network_')) return device.network.call(tool, args);
  switch (tool) {
    case 'describe_ui':
      return { text: json(args.reading_order === true ? readingOrder(device) : { ...uiTree(device), omitted: 0 }) };
    case 'accessibility_audit':
      return {
        text: json({
          issues: [], elementsChecked: 0, contrastChecked: 0,
          notes: ['The demo runs no audit: its devices are pictures of Lakeside drawn in this page. Reading Order lists the screen’s elements.'],
          text: '',
        }),
      };
    case 'list_apps':
      return { text: apps(device, args) };
    case 'get_foreground_app':
      return { text: `Foreground app: Lakeside (${device.spec.bundleId}).` };
    case 'launch_app': {
      const bundleId = typeof args.bundle_id === 'string' ? args.bundle_id : '';
      if (!bundleId) return { text: 'launch_app: bundle_id is required.', isError: true };
      if (bundleId !== device.spec.bundleId) {
        return { text: `The demo’s ${device.spec.name} runs only Lakeside, so it cannot open ${bundleId}.`, isError: true };
      }
      device.app.relaunch();
      return { text: `Launched ${bundleId}.` };
    }
    case 'read_logs':
      return { text: readLogs(device, args, now) };
    case 'list_crash_reports':
      return { text: json({ reports: [] }) };
    case 'get_device_settings':
      return { text: readSettings(device) };
    case 'set_device_setting':
      return setSetting(device, args);
    case 'set_location': {
      const { latitude, longitude } = args;
      if (typeof latitude !== 'number' || typeof longitude !== 'number' || Math.abs(latitude) > 90 || Math.abs(longitude) > 180) {
        return { text: 'set_location: latitude must be from -90 to 90 and longitude from -180 to 180.', isError: true };
      }
      device.location = { latitude, longitude };
      return {
        text: `Set the location of ${device.spec.name} to ${number(latitude)}, ${number(longitude)}. Apps see it until clear_location.`,
      };
    }
    case 'clear_location':
      device.location = null;
      return { text: `Cleared the simulated location of ${device.spec.name}; it uses its own location again.` };
    default:
      return { text: `"${tool}" is not one of the tools a browser may call.`, isError: true };
  }
}

/** Whether the demo offers a tool. */
export function offers(tool: string): boolean {
  return TOOLS.some((entry) => entry.name === tool);
}
