// Fails if any npm package in package-lock.json has a licence outside the
// allowlists below. Packages that ship in the app (not "dev") get the stricter
// list; build and test tools may also use weak copyleft or data licences,
// because none of their code ends up in dist/.
//
// CI's Licences job runs this next to `cargo deny` (deny.toml has the list for crates).
//
// With --print, it writes the licence texts of the packages that ship instead, for
// scripts/third-party-licenses.sh.

import { readdirSync, readFileSync } from 'node:fs';

const SHIPPED = new Set(['MIT', 'ISC', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', '0BSD']);
const TOOLING = new Set([
  ...SHIPPED,
  'BlueOak-1.0.0',
  'MPL-2.0',
  'CC-BY-4.0',
  'CC0-1.0',
  'Python-2.0',
]);

const lockPath = new URL('../package-lock.json', import.meta.url);
const lock = JSON.parse(readFileSync(lockPath, 'utf8'));

// "(MIT OR Apache-2.0)" passes if any choice is allowed; AND needs all of them.
function allowed(expr, list) {
  const clean = expr.replace(/[()]/g, ' ').trim();
  if (/\sAND\s/.test(clean)) return clean.split(/\s+AND\s+/).every((p) => allowed(p, list));
  return clean.split(/\s+OR\s+/).some((p) => list.has(p.trim()));
}

const problems = [];
let count = 0;
for (const [path, pkg] of Object.entries(lock.packages ?? {})) {
  if (path === '') continue;
  count++;
  const licence = typeof pkg.license === 'string' ? pkg.license : undefined;
  const list = pkg.dev ? TOOLING : SHIPPED;
  if (!licence || !allowed(licence, list)) {
    problems.push(
      `${path.replace(/^.*node_modules\//, '')}: ${licence ?? 'no licence'}${pkg.dev ? ' (dev)' : ''}`,
    );
  }
}

if (problems.length > 0) {
  console.error(
    `Licences not on the allowlist (scripts/check-licenses.mjs):\n  ${problems.join('\n  ')}`,
  );
  process.exit(1);
}

if (process.argv.includes('--print')) {
  const root = new URL('../', import.meta.url);
  for (const [path, pkg] of Object.entries(lock.packages)) {
    if (path === '' || pkg.dev) continue;
    const files = readdirSync(new URL(path, root)).filter((f) => /^(licen[cs]e|notice)/i.test(f));
    if (files.length === 0) throw new Error(`${path} has no licence file`);
    console.log(`---- ${path.replace(/^.*node_modules\//, '')} ${pkg.version} (${pkg.license})\n`);
    for (const f of files) console.log(readFileSync(new URL(`${path}/${f}`, root), 'utf8'));
  }
  process.exit(0);
}
console.log(`All ${count} npm packages have allowed licences.`);
