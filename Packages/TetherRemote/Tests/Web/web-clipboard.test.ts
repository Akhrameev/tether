import assert from 'node:assert/strict';
import test from 'node:test';
import {
  canGetClipboard,
  canSendClipboard,
  clipboardNotice,
  pasteboardTextFrom,
  readClipboard,
  sendClipboardArguments,
  writeClipboard,
} from '../../Web/src/lib/clipboard.ts';
import type { TextClipboard } from '../../Web/src/lib/clipboard.ts';
import type { RemoteResult } from '../../Web/src/types.ts';

const reply = (text: string, isError = false): RemoteResult =>
  ({ type: 'tool', text, isError, truncated: false });

/** A clipboard held in memory, or one that refuses as a browser does without permission. */
function clipboard(initial: string, refuses = false): TextClipboard & { text: string } {
  return {
    text: initial,
    async readText() {
      if (refuses) throw new DOMException('Read permission denied.', 'NotAllowedError');
      return this.text;
    },
    async writeText(value: string) {
      if (refuses) throw new DOMException('Write permission denied.', 'NotAllowedError');
      this.text = value;
    },
  };
}

test('the items are offered only when the host lists their tools', () => {
  assert.equal(canSendClipboard(new Set(['paste_text'])), true);
  assert.equal(canGetClipboard(new Set(['paste_text'])), false);
  assert.equal(canGetClipboard(new Set(['get_pasteboard'])), true);
  assert.equal(canSendClipboard(new Set()), false);
});

test('sending puts the text on the pasteboard without pasting it', () => {
  assert.deepEqual(sendClipboardArguments('Xin chào 👋'), { text: 'Xin chào 👋', insert: false });
});

test('the reply of get_pasteboard gives its text, or null when it holds none', () => {
  assert.equal(pasteboardTextFrom(reply('{"text":"line one\\nline two"}')), 'line one\nline two');
  assert.equal(pasteboardTextFrom(reply('{"text":null}')), null);
  assert.equal(pasteboardTextFrom(reply('{"text":""}')), null);
  assert.throws(() => pasteboardTextFrom(reply('Declined.', true)), /Declined/);
});

test('the browser clipboard is read and written, and a refusal is reported, not thrown', async () => {
  const allowed = clipboard('from the browser');
  assert.deepEqual(await readClipboard(allowed), { text: 'from the browser' });
  assert.equal(await writeClipboard(allowed, 'from the device'), true);
  assert.equal(allowed.text, 'from the device');

  const refused = clipboard('kept', true);
  assert.deepEqual(await readClipboard(refused), { refused: true });
  assert.equal(await writeClipboard(refused, 'from the device'), false);
  assert.equal(refused.text, 'kept');

  assert.deepEqual(await readClipboard(null), { refused: true });
  assert.equal(await writeClipboard(null, 'anything'), false);
});

test('the notices name the device', () => {
  assert.equal(clipboardNotice.sent('Test iPhone'), 'Sent the clipboard to Test iPhone.');
  assert.equal(clipboardNotice.nothingToGet('Test iPhone'), 'Test iPhone’s pasteboard holds no text.');
});
