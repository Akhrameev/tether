// Draws what a demo device's screen shows: the screenshot for Lakeside's current screen, with
// what the screenshots cannot hold drawn over it (the heart once saved, a busy button, the text
// typed into the sign-in form, its error line), turned the way the device is held, and encoded as
// the JPEG frames of the page's MJPEG decoder or as a PNG screenshot.

import type { Orientation } from '../types.ts';
import { uprightToNative } from './geometry.ts';
import { SIGN_IN_ERRORS, placeOf, type AppState } from './lakeside.ts';
import { FLOW, type Appearance, type Box, type Layout, type PictureName } from './screens.ts';

export interface View {
  layout: Layout;
  appearance: Appearance;
  state: AppState;
  /** Milliseconds since a busy screen began, for its spinner. */
  busyMs: number;
  /** The platform, for the spinner's look. */
  platform: 'ios' | 'android';
  /** A change of screen under way: the screen it comes from, and how far it has faded in (0–1). */
  transition?: { from: View; progress: number };
}

type Canvas = OffscreenCanvas | HTMLCanvasElement;
type Context = OffscreenCanvasRenderingContext2D | CanvasRenderingContext2D;

function makeCanvas(width: number, height: number): Canvas {
  if (typeof OffscreenCanvas !== 'undefined') return new OffscreenCanvas(width, height);
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  return canvas;
}

function context(canvas: Canvas): Context {
  const ctx = canvas.getContext('2d', { willReadFrequently: false }) as Context | null;
  if (!ctx) throw new Error('This browser cannot draw the demo’s screens.');
  return ctx;
}

async function encode(canvas: Canvas, type: string, quality?: number): Promise<Uint8Array> {
  const blob = 'convertToBlob' in canvas
    ? await canvas.convertToBlob({ type, quality })
    : await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((result) => (result ? resolve(result) : reject(new Error('The picture could not be encoded.'))), type, quality);
    });
  return new Uint8Array(await blob.arrayBuffer());
}

const pictures = new Map<string, Promise<ImageBitmap>>();

/** Loads a screenshot once. */
export function loadPicture(url: URL): Promise<ImageBitmap> {
  let loading = pictures.get(url.href);
  if (!loading) {
    loading = fetch(url).then((response) => {
      if (!response.ok) throw new Error(`A screen of the demo could not be loaded (HTTP ${response.status}).`);
      return response.blob();
    }).then((blob) => createImageBitmap(blob));
    pictures.set(url.href, loading);
    // A failed load may be tried again.
    loading.catch(() => pictures.delete(url.href));
  }
  return loading;
}

function pictureURL(layout: Layout, appearance: Appearance, name: PictureName): URL | undefined {
  return layout.pictures[appearance][name] ?? layout.pictures.light[name];
}

/** The picture a state shows, falling back to the plain form where a layout has no error form. */
function pictureFor(layout: Layout, appearance: Appearance, state: AppState): { name: PictureName; url: URL } {
  let name = FLOW[state.screen].picture;
  if (name === 'signin' && state.error && pictureURL(layout, appearance, 'signinError')) name = 'signinError';
  const url = pictureURL(layout, appearance, name);
  if (!url) throw new Error(`The demo has no picture of ${state.screen}.`);
  return { name, url };
}

/** Starts loading what a layout's screens need, so a tap does not wait for the network. */
export function preload(layout: Layout, appearance: Appearance): void {
  for (const url of Object.values(layout.pictures[appearance])) {
    if (url) void loadPicture(url).catch(() => undefined);
  }
}

function sample(ctx: Context, x: number, y: number): string {
  const [r, g, b] = ctx.getImageData(Math.round(x), Math.round(y), 1, 1).data;
  return `rgb(${r}, ${g}, ${b})`;
}

/** A heart, filled, centred on (`x`, `y`), `size` points wide. */
function heart(ctx: Context, x: number, y: number, size: number, color: string): void {
  const s = size / 2;
  ctx.save();
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.moveTo(x, y + s * 0.9);
  ctx.bezierCurveTo(x - s * 0.35, y + s * 0.6, x - s, y + s * 0.15, x - s, y - s * 0.3);
  ctx.bezierCurveTo(x - s, y - s * 0.85, x - s * 0.35, y - s * 1.05, x, y - s * 0.55);
  ctx.bezierCurveTo(x + s * 0.35, y - s * 1.05, x + s, y - s * 0.85, x + s, y - s * 0.3);
  ctx.bezierCurveTo(x + s, y + s * 0.15, x + s * 0.35, y + s * 0.6, x, y + s * 0.9);
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

function spinner(ctx: Context, x: number, y: number, radius: number, ms: number, platform: 'ios' | 'android'): void {
  ctx.save();
  ctx.strokeStyle = '#ffffff';
  ctx.lineCap = 'round';
  if (platform === 'android') {
    const start = (ms / 1000) * Math.PI * 2.4;
    ctx.lineWidth = radius * 0.28;
    ctx.beginPath();
    ctx.arc(x, y, radius * 0.8, start, start + Math.PI * 1.3);
    ctx.stroke();
  } else {
    const spokes = 8;
    const step = Math.floor(ms / 110) % spokes;
    ctx.lineWidth = radius * 0.22;
    for (let index = 0; index < spokes; index += 1) {
      const angle = (index / spokes) * Math.PI * 2 - Math.PI / 2;
      ctx.globalAlpha = 0.25 + 0.75 * (((index - step + spokes) % spokes) / (spokes - 1));
      ctx.beginPath();
      ctx.moveTo(x + Math.cos(angle) * radius * 0.45, y + Math.sin(angle) * radius * 0.45);
      ctx.lineTo(x + Math.cos(angle) * radius, y + Math.sin(angle) * radius);
      ctx.stroke();
    }
  }
  ctx.restore();
}

/** A button drawn busy: its title replaced with a spinner and `title`. */
function busyButton(ctx: Context, view: View, box: Box, title: string): void {
  const [x, y, w, h] = box;
  const fill = sample(ctx, x + 8, y + h / 2);
  ctx.fillStyle = fill;
  ctx.fillRect(x + 14, y + 6, w - 28, h - 12);
  const font = view.layout.styles;
  ctx.font = `600 ${font.buttonFont}px ${font.font}`;
  ctx.textBaseline = 'middle';
  ctx.fillStyle = '#ffffff';
  const textWidth = ctx.measureText(title).width;
  const gap = 8;
  const radius = font.buttonFont * 0.55;
  const start = x + (w - (radius * 2 + gap + textWidth)) / 2;
  spinner(ctx, start + radius, y + h / 2, radius, view.busyMs, view.platform);
  ctx.textAlign = 'left';
  ctx.fillText(title, start + radius * 2 + gap, y + h / 2 + 1);
}

function field(ctx: Context, view: View, box: Box, value: string, placeholder: string, focused: boolean, secure: boolean): void {
  const [x, y, w, h] = box;
  const styles = view.layout.styles;
  ctx.fillStyle = sample(ctx, x + 6, y + h / 2);
  ctx.fillRect(x + 6, y + 6, w - 12, h - 12);
  ctx.font = `${styles.fieldFont}px ${styles.font}`;
  ctx.textBaseline = 'middle';
  ctx.textAlign = 'left';
  const text = secure ? '•'.repeat(value.length) : value;
  const left = x + styles.fieldInset;
  if (text) {
    ctx.fillStyle = styles.fieldText[view.appearance];
    ctx.fillText(text, left, y + h / 2 + 1, w - styles.fieldInset * 2);
  } else {
    ctx.fillStyle = styles.placeholder[view.appearance];
    ctx.fillText(placeholder, left, y + h / 2 + 1);
  }
  if (focused) {
    const end = left + Math.min(text ? ctx.measureText(text).width + 1 : 0, w - styles.fieldInset * 2);
    ctx.fillStyle = '#105bff';
    ctx.fillRect(end, y + h / 2 - styles.fieldFont * 0.62, 2, styles.fieldFont * 1.24);
  }
}

/** The screen as the app draws it, upright, one pixel per point. */
export async function drawUpright(view: View): Promise<Canvas> {
  const { layout, appearance, state } = view;
  const { width, height } = layout.size;
  const shown = pictureFor(layout, appearance, state);
  const base = await loadPicture(shown.url);
  const canvas = makeCanvas(width, height);
  const ctx = context(canvas);
  ctx.drawImage(base, 0, 0, width, height);
  const flow = FLOW[state.screen];

  // The heart: copied from a picture that shows it the other way, or drawn when none does.
  const heartBox = layout.places.heart;
  if (flow.heart && heartBox) {
    const pictureSaved = layout.savedHeartIn.includes(shown.name);
    if (pictureSaved !== state.favorite) {
      const sourceName = state.favorite ? layout.heartFrom.saved : layout.heartFrom.empty;
      const source = sourceName ? pictureURL(layout, appearance, sourceName) : undefined;
      const [x, y, w, h] = heartBox;
      if (source) {
        const from = await loadPicture(source);
        ctx.drawImage(from, x, y, w, h, x, y, w, h);
      } else if (state.favorite) {
        ctx.fillStyle = sample(ctx, x + 3, y + h / 2);
        ctx.beginPath();
        ctx.arc(x + w / 2, y + h / 2, Math.min(w, h) / 2 - 2.5, 0, Math.PI * 2);
        ctx.fill();
        heart(ctx, x + w / 2, y + h / 2 + 0.5, Math.min(w, h) * 0.62, layout.styles.heartColor[appearance]);
      }
    }
  }

  // Stays marks a saved listing on its row.
  const staysHeart = layout.places.staysHeart;
  if (state.screen === 'stays' && staysHeart && layout.staysHeartIn) {
    const pictured = layout.staysHeartIn.includes(appearance);
    const [x, y, w, h] = staysHeart;
    if (pictured && !state.favorite) {
      ctx.fillStyle = sample(ctx, x - 3, y + h / 2);
      ctx.fillRect(x - 1, y - 1, w + 2, h + 2);
    } else if (!pictured && state.favorite) {
      heart(ctx, x + w / 2, y + h / 2, Math.min(w, h), layout.styles.heartColor[appearance]);
    }
  }

  if (state.screen === 'reserving' && layout.places.reserve) {
    busyButton(ctx, view, layout.places.reserve, 'Reserving…');
  }

  if (state.screen === 'signin' || state.screen === 'signing-in') {
    const email = placeOf(layout, state, 'email');
    const password = placeOf(layout, state, 'password');
    if (email) field(ctx, view, email, state.email, 'Email', state.focus === 'email', false);
    if (password) field(ctx, view, password, state.password, 'Password', state.focus === 'password', true);
    const line = layout.places.errorLine;
    if (line && (state.error || shown.name === 'signinError')) {
      const [x, y, w, h] = line;
      ctx.fillStyle = sample(ctx, x + w - 2, y + 1);
      ctx.fillRect(x, y, w, h);
      if (state.error) {
        const styles = layout.styles;
        ctx.font = `${styles.errorFont}px ${styles.font}`;
        ctx.textBaseline = 'middle';
        ctx.textAlign = 'left';
        ctx.fillStyle = styles.error[appearance];
        ctx.fillText(SIGN_IN_ERRORS[state.error], x + 1, y + h / 2 + 1, w);
      }
    }
    if (state.screen === 'signing-in' && layout.places.signIn) {
      busyButton(ctx, view, layout.places.signIn, 'Signing in…');
    }
  }
  return canvas;
}

/** Screens already drawn that do not change while shown, so a fade draws each of them once. */
const still = new WeakMap<AppState, { appearance: Appearance; layout: Layout; canvas: Promise<Canvas> }>();

function isBusy(state: AppState): boolean {
  return state.screen === 'reserving' || state.screen === 'signing-in';
}

/** `drawUpright`, kept for a screen that has no spinner turning. */
function drawUprightOnce(view: View): Promise<Canvas> {
  if (isBusy(view.state)) return drawUpright(view);
  const kept = still.get(view.state);
  if (kept && kept.appearance === view.appearance && kept.layout === view.layout) return kept.canvas;
  const canvas = drawUpright(view);
  still.set(view.state, { appearance: view.appearance, layout: view.layout, canvas });
  canvas.catch(() => still.delete(view.state));
  return canvas;
}

/** The screen as it shows now: during a change of screen, the new one fading in over the old. */
async function drawShown(view: View): Promise<Canvas> {
  const transition = view.transition;
  if (!transition || transition.from.layout !== view.layout) return drawUpright(view);
  const [from, to] = await Promise.all([drawUprightOnce(transition.from), drawUprightOnce(view)]);
  const { width, height } = view.layout.size;
  const canvas = makeCanvas(width, height);
  const ctx = context(canvas);
  ctx.drawImage(from, 0, 0);
  ctx.globalAlpha = transition.progress;
  ctx.drawImage(to, 0, 0);
  return canvas;
}

/**
 * The screen as the device's display holds it: native portrait, `width` × `height` pixels, with
 * the upright picture turned by `orientation`.
 */
export async function drawNative(view: View, orientation: Orientation, width: number, height: number): Promise<Canvas> {
  const upright = await drawShown(view);
  const { width: uw, height: uh } = view.layout.size;
  const canvas = makeCanvas(width, height);
  const ctx = context(canvas);
  // Where the upright picture's corners land on the display, as fractions of it.
  const origin = uprightToNative({ x: 0, y: 0 }, orientation);
  const right = uprightToNative({ x: 1, y: 0 }, orientation);
  const down = uprightToNative({ x: 0, y: 1 }, orientation);
  ctx.imageSmoothingQuality = 'high';
  ctx.setTransform(
    ((right.x - origin.x) * width) / uw,
    ((right.y - origin.y) * height) / uw,
    ((down.x - origin.x) * width) / uh,
    ((down.y - origin.y) * height) / uh,
    origin.x * width,
    origin.y * height,
  );
  ctx.drawImage(upright, 0, 0, uw, uh);
  return canvas;
}

/** A frame of the stream: JPEG, as the page's MJPEG decoder takes it. */
export async function renderFrame(view: View, orientation: Orientation, width: number, height: number): Promise<Uint8Array> {
  return encode(await drawNative(view, orientation, width, height), 'image/jpeg', 0.86);
}

/**
 * The screen upright, as the device is held, `width` × `height` pixels, as a bitmap for a copy of
 * the screen drawn by the embedding page: the same picture the streams get, fades included.
 */
export async function renderPicture(view: View, width: number, height: number): Promise<ImageBitmap> {
  const upright = await drawShown(view);
  const { width: uw, height: uh } = view.layout.size;
  if (width === uw && height === uh) return createImageBitmap(upright);
  return createImageBitmap(upright, { resizeWidth: width, resizeHeight: height, resizeQuality: 'high' });
}

/** A screenshot: PNG, upright, one pixel per point, as a simulator's screenshot is. */
export async function renderScreenshot(view: View): Promise<Uint8Array> {
  return encode(await drawUpright(view), 'image/png');
}
