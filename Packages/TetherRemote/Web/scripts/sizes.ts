// Prints what a built folder weighs as a browser receives it: each file's size compressed with
// Brotli (text) or as it is (pictures, already compressed), largest first, and the total. Used by
// `npm run build:demo`; nothing is written.
//
//   node scripts/sizes.ts <built folder>

import { readdirSync, readFileSync, statSync } from 'node:fs';
import { extname, join, relative } from 'node:path';
import { brotliCompressSync, constants } from 'node:zlib';

const COMPRESSIBLE = new Set(['.html', '.js', '.css', '.svg', '.json', '.txt']);

const folder = process.argv[2];
if (!folder) {
  console.error('usage: node scripts/sizes.ts <built folder>');
  process.exit(2);
}

function files(directory: string): string[] {
  return readdirSync(directory).flatMap((name) => {
    const path = join(directory, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

const rows = files(folder)
  .filter((path) => !path.endsWith('.br') && !path.endsWith('.gz') && !path.endsWith('LICENSES.txt'))
  .map((path) => {
    const data = readFileSync(path);
    const sent = COMPRESSIBLE.has(extname(path))
      ? brotliCompressSync(data, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }).length
      : data.length;
    return { name: relative(folder, path), size: data.length, sent };
  })
  .sort((a, b) => b.sent - a.sent);

const kb = (bytes: number) => `${(bytes / 1024).toFixed(1)} KB`.padStart(10);
for (const row of rows) console.log(`${kb(row.sent)}  ${kb(row.size)}  ${row.name}`);
const total = rows.reduce((sum, row) => sum + row.sent, 0);
console.log(`${kb(total)}  in all, as sent with Brotli (first column; the second is the file's size)`);
