// Fails if any npm package in package-lock.json has a licence outside the
// allowlists below. Packages that ship in the app (not "dev") get the stricter
// list; build and test tools may also use weak copyleft or data licences,
// because none of their code ends up in dist/.
//
// Roadmap phase A6 owns the project's licence checks; until its CI job exists
// this script runs in the UI job, and A6 can call it from there.

import { readFileSync } from 'node:fs';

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
console.log(`All ${count} npm packages have allowed licences.`);
