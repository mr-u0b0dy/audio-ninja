// Writes what crates/daemon/openapi.yaml says about each endpoint into the API reference.
//
//   node scripts/api-reference.mjs           writes the page
//   node scripts/api-reference.mjs --check   fails if the page is out of date (part of `npm run lint`)
//
// The page has a heading for each endpoint, such as `### \`GET /status\``. Under it, between the two
// comments, comes what the endpoint is for, what to send and the answers. What follows the second
// comment (examples, and what the fields of an answer mean) is written by hand. This stops if an
// endpoint has no heading, or a heading no endpoint.

import { readFileSync, writeFileSync } from 'node:fs';

import { load } from 'js-yaml';

const API = new URL('../../crates/daemon/openapi.yaml', import.meta.url);
const PAGE = new URL('../src/content/docs/api/reference.md', import.meta.url);
const START = '<!-- From openapi.yaml, by scripts/api-reference.mjs -->';
const END = '<!-- By hand from here -->';
const WIDTH = 118;

function fail(problems) {
  console.error(problems.join('\n'));
  process.exit(1);
}

const api = load(readFileSync(API, 'utf8'));

/** A `$ref` replaced by what it points at. What is written next to it, such as a description, wins. */
function resolve(node) {
  if (!node?.$ref) return node;
  const { $ref, ...rest } = node;
  const target = $ref.split('/').slice(1).reduce((at, key) => at[key], api);
  return { ...resolve(target), ...rest };
}

const oneLine = (text = '') => String(text).trim().replace(/\s+/g, ' ');
const sentence = (text) => (/[.:?!]$/.test(text) || text === '' ? text : `${text}.`);
/** `<` outside `code` would be HTML in Markdown. */
const markdown = (text) => text.replace(/(`[^`]*`)|</g, (match, inCode) => inCode ?? '\\<');
const cell = (text) => markdown(oneLine(text)).replaceAll('|', '\\|');
const number = (value) => String(value).replace(/^-/, '−');
const code = (value) => `\`${value === '' ? '""' : value}\``;

/** What a value may be, in words: "whole number, 1 to 20, default 10". */
function valueOf(schema) {
  const parts = [];
  const options = schema.oneOf ?? schema.anyOf;
  if (options) parts.push(options.map((option) => valueOf(resolve(option))).join(', or '));
  else if (schema.enum) {
    const values = schema.enum.filter((value) => value !== null).map(code);
    if (schema.nullable) values.push(code('null'));
    parts.push(values.length === 1 ? values[0] : `${values.slice(0, -1).join(', ')} or ${values.at(-1)}`);
  } else if (schema.type === 'array') {
    const items = resolve(schema.items ?? {});
    parts.push(items.properties ? 'list' : `list of ${valueOf(items)}`);
  } else {
    const names = { string: 'text', integer: 'whole number', number: 'number', boolean: '`true` or `false`' };
    parts.push(names[schema.type] ?? 'object');
  }
  const { minimum: min, maximum: max } = schema;
  if (min !== undefined && max !== undefined) parts.push(`${number(min)} to ${number(max)}`);
  else if (min !== undefined) parts.push(`${number(min)} or more`);
  else if (max !== undefined) parts.push(`at most ${number(max)}`);
  if (schema.maxLength) parts.push(`at most ${schema.maxLength} characters`);
  if (schema.maxItems) parts.push(`at most ${schema.maxItems}`);
  if (schema.nullable && !options && !schema.enum) parts.push('or `null`');
  if (schema.default !== undefined) {
    parts.push(`default ${typeof schema.default === 'number' ? number(schema.default) : code(schema.default)}`);
  }
  return parts.join(', ');
}

/** The rows for the fields of a body, those inside lists and objects as `speakers[].id`. */
function fieldRows(schema, prefix = '') {
  const { properties = {}, required = [], allOf = [] } = schema;
  const rows = allOf.flatMap((part) => fieldRows(resolve(part), prefix));
  for (const [name, property] of Object.entries(properties)) {
    const field = resolve(property);
    const needed = required.includes(name) ? ' (required)' : '';
    rows.push([`${code(prefix + name)}${needed}`, valueOf(field), field.description]);
    const items = field.type === 'array' ? resolve(field.items ?? {}) : field;
    if (items.properties || items.allOf) {
      rows.push(...fieldRows(items, `${prefix}${name}${field.type === 'array' ? '[]' : ''}.`));
    }
  }
  return rows;
}

function table(header, rows) {
  const line = (cells) => `| ${cells.join(' | ')} |`;
  return [line(header), line(header.map(() => '---')), ...rows.map((row) => line(row.map(cell)))].join('\n');
}

/** Paragraphs and lists of a description, with long lines broken. */
function prose(text) {
  return markdown(text)
    .trim()
    .split(/\n\s*\n/)
    .map((block) => {
      if (/^[-*] /m.test(block)) return block;
      const lines = [''];
      for (const word of oneLine(block).split(' ')) {
        if (lines.at(-1).length + word.length + 1 > WIDTH) lines.push('');
        lines[lines.length - 1] = `${lines.at(-1)} ${word}`.trim();
      }
      return lines.join('\n');
    })
    .join('\n\n');
}

/** The endpoint that showed the fields of a body first, by the body's name in openapi.yaml. */
const shownBy = new Map();

function describe(name, path, operation) {
  const blocks = [];
  blocks.push(prose(`${sentence(oneLine(operation.summary))} ${operation.description ?? ''}`));

  const rows = [...(path.parameters ?? []), ...(operation.parameters ?? [])].map((reference) => {
    const { name, in: place, required, schema, description } = resolve(reference);
    const shown = place === 'path' ? `{${name}}` : place === 'query' ? `?${name}` : name;
    const type = resolve(schema ?? {});
    return [`${code(shown)}${required && place !== 'path' ? ' (required)' : ''}`, valueOf(type), description ?? type.description];
  });
  const body = resolve(operation.requestBody);
  for (const [type, { schema }] of Object.entries(body?.content ?? {})) {
    const first = shownBy.get(schema.$ref);
    if (schema.$ref && !first) shownBy.set(schema.$ref, name);
    if (first) rows.push(['the body', `as for ${code(first)}`, '']);
    else if (type === 'application/json') rows.push(...fieldRows(resolve(schema)));
    else rows.push(['the body', code(type), body.description]);
  }
  if (rows.length > 0) blocks.push(table(['Send', 'Value', 'Meaning'], rows));

  const answers = Object.entries(operation.responses).map(([status, reference]) => {
    const { description, content } = resolve(reference);
    const empty = status.startsWith('2') && !content ? ' No body.' : '';
    return [code(status), `${empty ? sentence(oneLine(description)) : description}${empty}`];
  });
  // One answer that everybody expects needs no table: the example shows it.
  if (answers.length > 1 || !resolve(operation.responses[200])?.content) {
    blocks.push(table(['Answer', 'Meaning'], answers));
  }
  return blocks.join('\n\n');
}

const endpoints = new Map();
for (const [address, path] of Object.entries(api.paths)) {
  for (const method of ['get', 'post', 'put', 'delete']) {
    const name = `${method.toUpperCase()} ${address}`;
    if (path[method]) endpoints.set(name, describe(name, path, path[method]));
  }
}

const before = readFileSync(PAGE, 'utf8').replaceAll('\r\n', '\n');
const problems = [];
const seen = new Set();
const after = before
  .split(/^(?=#{2,4} )/m)
  .map((section) => {
    const [heading, ...rest] = section.split('\n');
    const name = /^#+ `([A-Z]+ [^`]+)`$/.exec(heading)?.[1];
    if (!name) return section;
    if (!endpoints.has(name)) problems.push(`"${name}" is not in openapi.yaml`);
    if (seen.has(name)) problems.push(`"${name}" is there twice`);
    seen.add(name);
    const text = rest.join('\n');
    const byHand = (text.includes(END) ? text.slice(text.indexOf(END) + END.length) : text).trim();
    return `${[heading, START, endpoints.get(name), END, byHand].filter(Boolean).join('\n\n')}\n\n`;
  })
  .join('')
  .trimEnd()
  .concat('\n');
for (const name of endpoints.keys()) {
  if (!seen.has(name)) problems.push(`"${name}" has no heading on the page: add "### \`${name}\`" where it belongs`);
}
if (problems.length > 0) fail(problems.map((problem) => `src/content/docs/api/reference.md: ${problem}`));

if (process.argv.includes('--check')) {
  if (after !== before) {
    fail(['src/content/docs/api/reference.md does not match openapi.yaml. Run `npm run api-reference` in docs-site/.']);
  }
} else {
  writeFileSync(PAGE, after);
}
