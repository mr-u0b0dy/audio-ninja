// Carries new pictures for e2e/screenshots/ out of a CI run through its log, for whoever has no
// browser like CI's (CONTRIBUTING.md, "Screenshots of the app").
//
//   node scripts/screenshots.mjs print         in CI: write the pictures git sees as changed
//   ... | node scripts/screenshots.mjs save    at home: read a job's log, save the pictures in it

import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const folder = fileURLToPath(new URL('../e2e/screenshots', import.meta.url));
const LINE = 4000;

function print() {
  const git = ['ls-files', '--others', '--modified', '--exclude-standard', '-z', '--', '*.png'];
  mkdirSync(folder, { recursive: true });
  const changed = execFileSync('git', git, { cwd: folder, encoding: 'utf8' });
  const names = [...new Set(changed.split('\0').filter(Boolean))].sort();
  console.log(names.length ? `New pictures: ${names.join(', ')}` : 'No picture has changed.');
  for (const name of names) {
    const data = readFileSync(join(folder, name), 'base64');
    const parts = Math.ceil(data.length / LINE);
    for (let i = 0; i < parts; i++) {
      console.log(`picture ${name} ${i + 1}/${parts} ${data.slice(i * LINE, (i + 1) * LINE)}`);
    }
  }
}

function save() {
  const pictures = new Map();
  const line = /\bpicture ([a-z0-9-]+\.png) (\d+)\/(\d+) ([A-Za-z0-9+/=]+)\s*$/gm;
  for (const [, name, part, parts, data] of readFileSync(0, 'utf8').matchAll(line)) {
    const picture = pictures.get(name) ?? { parts: Number(parts), data: [] };
    picture.data[Number(part) - 1] = data;
    pictures.set(name, picture);
  }
  if (pictures.size === 0) throw new Error('There are no pictures in this log.');
  mkdirSync(folder, { recursive: true });
  for (const [name, { parts, data }] of pictures) {
    if (data.filter(Boolean).length !== parts) throw new Error(`${name} isn't complete.`);
    writeFileSync(join(folder, basename(name)), Buffer.from(data.join(''), 'base64'));
    console.log(`Saved ${name}`);
  }
}

const commands = { print, save };
const command = commands[process.argv[2]];
if (!command) throw new Error('Use: screenshots.mjs print | save');
command();
