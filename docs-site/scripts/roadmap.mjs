// Copies the status of every roadmap item from the plan's table to the public roadmap page.
//
//   node scripts/roadmap.mjs           writes the page
//   node scripts/roadmap.mjs --check   fails if the page is out of date (part of `npm run lint`)
//
// The page's rows are written by hand: what it is, a status, and the codes of its items in the plan.
// This fills in the status, and stops if an item of the plan has no row, or a row no item.

import { readFileSync, writeFileSync } from 'node:fs';

const PLAN = new URL('../../.claude/PRPs/prds/v0.2-platform-roadmap.prd.md', import.meta.url);
const PAGE = new URL('../src/content/docs/todo/index.md', import.meta.url);

const STATUSES = ['pending', 'in-progress', 'complete', 'rolling'];

function fail(problems) {
  console.error(problems.join('\n'));
  process.exit(1);
}

/** The cells of a table row, without the outer pipes. */
const cells = (line) => line.split('|').slice(1, -1).map((cell) => cell.trim());

// The table that starts with | ID | Phase | Track | Status |, up to the first line after it.
const plan = new Map();
const lines = readFileSync(PLAN, 'utf8').split(/\r?\n/);
const start = lines.findIndex((line) => line.startsWith('| ID | Phase | Track | Status |'));
for (const line of lines.slice(start + 2)) {
  if (!line.startsWith('|')) break;
  const [id, , , status] = cells(line);
  if (!STATUSES.includes(status)) fail([`The plan has an unknown status for ${id}: "${status}"`]);
  plan.set(id, status);
}

if (start < 0 || plan.size === 0) fail(['The plan has no table of items']);

function statusOf(ids) {
  const all = ids.map((id) => plan.get(id));
  if (all.every((status) => status === 'complete')) return 'Done';
  if (all.includes('complete')) return 'Partly done';
  if (all.includes('in-progress')) return 'In progress';
  return all.includes('rolling') ? 'Ongoing' : 'Planned';
}

const problems = [];
const seen = new Set();
const before = readFileSync(PAGE, 'utf8');
const after = before.replace(/^\|.*\| *[A-Z]\d+(?:, [A-Z]\d+)* *\|$/gm, (line) => {
  const row = cells(line);
  const ids = row.at(-1).split(', ');
  for (const id of ids) {
    if (!plan.has(id)) problems.push(`The page has ${id}, which is not in the plan`);
    if (seen.has(id)) problems.push(`The page has ${id} twice`);
    seen.add(id);
  }
  return `| ${row[0]} | ${statusOf(ids)} | ${row.at(-1)} |`;
});
for (const id of plan.keys()) {
  if (!seen.has(id)) problems.push(`${id} is in the plan but not on the page: add a row for it`);
}
if (problems.length > 0) fail(problems.map((problem) => `src/content/docs/todo/index.md: ${problem}`));

if (process.argv.includes('--check')) {
  if (after !== before) {
    fail(['src/content/docs/todo/index.md does not match the plan. Run `npm run roadmap` in docs-site/.']);
  }
} else {
  writeFileSync(PAGE, after);
}
