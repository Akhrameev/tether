// Brings a capture of Lakeside's screens into the demo build. Every picture `src/demo/screens.ts`
// names is read from `<library>/shots/<name>.png` and written to `src/demo/screens/<name>.webp` at
// `PICTURE_SCALE` pixels per point of its layout, scaled down from the capture's own resolution
// and encoded with cwebp (libwebp: `brew install webp`, or set CWEBP to its path).
//
//   npm run screens -- <library folder> [<name> ...]
//
// With names, only those pictures are converted. A picture the library lacks is reported and the
// others are still converted; a capture whose proportions are not its layout's is refused, since
// every control rectangle in `screens.ts` would then be off.

import { execFileSync } from 'node:child_process';
import { closeSync, existsSync, openSync, readSync, statSync } from 'node:fs';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DEVICES, PICTURE_SCALE, type Layout } from '../src/demo/screens.ts';

/** Clean text edges and no visible blocks in the photos, at about 90 KB a phone screen. */
const QUALITY = 82;

const [library, ...only] = process.argv.slice(2);
if (!library) {
  console.error('usage: npm run screens -- <library folder> [<name> ...]');
  process.exit(2);
}

function cwebp(): string {
  const candidates = [process.env.CWEBP, '/opt/homebrew/bin/cwebp', '/usr/local/bin/cwebp', '/usr/bin/cwebp'];
  const found = candidates.find((path) => path && existsSync(path));
  if (found) return found;
  try {
    return execFileSync('which', ['cwebp'], { encoding: 'utf8' }).trim();
  } catch {
    console.error('cwebp was not found: install libwebp (`brew install webp`) or set CWEBP to its path.');
    process.exit(2);
  }
}

/** The size of a PNG in pixels, from its header. */
function pngSize(path: string): { width: number; height: number } {
  const header = Buffer.alloc(24);
  const file = openSync(path, 'r');
  readSync(file, header, 0, 24, 0);
  closeSync(file);
  if (header.toString('latin1', 12, 16) !== 'IHDR') throw new Error(`${path} is not a PNG`);
  return { width: header.readUInt32BE(16), height: header.readUInt32BE(20) };
}

// Every picture the demo names, with the layout it belongs to.
const pictures = new Map<string, Layout>();
for (const device of DEVICES) {
  for (const layout of [device.portrait, device.landscape, device.inner]) {
    if (!layout) continue;
    for (const set of Object.values(layout.pictures)) {
      for (const url of Object.values(set)) {
        if (url) pictures.set(basename(fileURLToPath(url), '.webp'), layout);
      }
    }
  }
}

const unknown = only.filter((name) => !pictures.has(name));
if (unknown.length) {
  console.error(`screens.ts names no picture called ${unknown.join(', ')}.`);
  process.exit(2);
}

const encoder = cwebp();
const output = fileURLToPath(new URL('../src/demo/screens/', import.meta.url));
const missing: string[] = [];
let written = 0;
for (const [name, layout] of pictures) {
  if (only.length && !only.includes(name)) continue;
  const source = join(library, 'shots', `${name}.png`);
  if (!existsSync(source)) {
    missing.push(name);
    continue;
  }
  const { width, height } = pngSize(source);
  const points = layout.size;
  if (Math.abs(width / height - points.width / points.height) > 0.005) {
    console.error(`${name}: ${width} × ${height} pixels is not the shape of ${points.width} × ${points.height} points.`);
    process.exit(1);
  }
  const target = { width: points.width * PICTURE_SCALE, height: points.height * PICTURE_SCALE };
  if (width < target.width) {
    console.error(`${name}: ${width} pixels wide is less than the ${target.width} the demo draws.`);
    process.exit(1);
  }
  const file = join(output, `${name}.webp`);
  execFileSync(encoder, [
    '-quiet', '-q', String(QUALITY), '-m', '6', '-sharp_yuv', '-noalpha', '-metadata', 'none',
    '-resize', String(target.width), String(target.height), source, '-o', file,
  ]);
  written += 1;
  console.log(`${(statSync(file).size / 1024).toFixed(1).padStart(7)} KB  ${name}.webp  ${target.width} × ${target.height}`);
}

console.log(`${written} pictures written to src/demo/screens/.`);
if (missing.length) {
  console.error(`Not in the library: ${missing.join(', ')}.`);
  process.exit(1);
}
