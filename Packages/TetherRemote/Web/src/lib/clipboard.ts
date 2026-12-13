// Send Clipboard and Get Clipboard, as in the Mac app's Edit menu: a device's pasteboard is its
// own, so the page moves text between it and the browser's clipboard on request. The browser
// may refuse the page its clipboard (no permission, or no secure context); the page then shows
// the text in a sheet to paste into or copy from by hand.

import type { RemoteResult } from '../types.ts';
import { parseJSON } from './tools.ts';

/** The tool that puts text on the device's pasteboard (`insert: false` leaves it there). */
export const SEND_CLIPBOARD_TOOL = 'paste_text';
/** The tool that reads the text on the device's pasteboard. */
export const GET_CLIPBOARD_TOOL = 'get_pasteboard';

/** Whether More Actions offers Send Clipboard: the host lists `paste_text` for the browser. */
export const canSendClipboard = (tools: ReadonlySet<string>): boolean => tools.has(SEND_CLIPBOARD_TOOL);

/** Whether More Actions offers Get Clipboard: the host lists `get_pasteboard` for the browser. */
export const canGetClipboard = (tools: ReadonlySet<string>): boolean => tools.has(GET_CLIPBOARD_TOOL);

/** The `paste_text` arguments that put `text` on the pasteboard without pasting it. */
export const sendClipboardArguments = (text: string): { text: string; insert: false } => ({ text, insert: false });

/** The text in `get_pasteboard`'s reply, or null when the pasteboard holds none. */
export function pasteboardTextFrom(result: RemoteResult): string | null {
  const reply = parseJSON<{ text?: unknown }>(result, 'pasteboard');
  return typeof reply?.text === 'string' && reply.text.length > 0 ? reply.text : null;
}

/** The part of the browser's Clipboard API the page uses, so tests can pass their own. */
export type TextClipboard = Pick<Clipboard, 'readText' | 'writeText'>;

/** The browser's clipboard, or null where the page has none (an insecure context). */
export function browserClipboard(): TextClipboard | null {
  return typeof navigator !== 'undefined' && navigator.clipboard ? navigator.clipboard : null;
}

/** What reading the browser's clipboard gave: its text, or that the browser refused. */
export type ClipboardRead = { text: string } | { refused: true };

/** Reads the browser's clipboard; a refusal (permission, focus, no API) is not an error. */
export async function readClipboard(clipboard: TextClipboard | null): Promise<ClipboardRead> {
  if (!clipboard?.readText) return { refused: true };
  try {
    return { text: await clipboard.readText() };
  } catch {
    return { refused: true };
  }
}

/** Writes the browser's clipboard, and says whether the browser let it. */
export async function writeClipboard(clipboard: TextClipboard | null, text: string): Promise<boolean> {
  if (!clipboard?.writeText) return false;
  try {
    await clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** What the page says once text has moved, or why none did. */
export const clipboardNotice = {
  nothingToSend: 'The clipboard holds no text to send.',
  sent: (device: string) => `Sent the clipboard to ${device}.`,
  nothingToGet: (device: string) => `${device}’s pasteboard holds no text.`,
  received: (device: string) => `Copied ${device}’s pasteboard to the clipboard.`,
};
