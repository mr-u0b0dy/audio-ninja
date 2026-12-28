import { existsSync, readFileSync } from 'node:fs';
import { mkdir, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const LIST = new URL('../old-addresses.json', import.meta.url);

/**
 * Keeps links to addresses the site once had working: writes a page at each one that goes to where
 * its content is now, heading included. GitHub Pages can't redirect by itself, and Astro's own
 * `redirects` drop the heading (`#…`) from the address.
 *
 * `old-addresses.json` maps each old address to the page (`to`) and, where a heading's name
 * changed, the old name to the new one (`headings`). When a page moves, change its `to` and add
 * the address it had. The build stops if a page or heading in the list doesn't exist.
 */
export function oldAddresses() {
  let config;
  return {
    name: 'old-addresses',
    hooks: {
      'astro:config:done': (options) => {
        config = options.config;
      },
      'astro:build:done': async ({ dir, logger }) => {
        const out = fileURLToPath(dir);
        const old = JSON.parse(readFileSync(LIST, 'utf8'));
        const problems = [];
        for (const [address, { to, headings = {} }] of Object.entries(old)) {
          const page = path.join(out, to, 'index.html');
          const file = path.join(out, address);
          if (existsSync(file)) {
            problems.push(`${address} is a page of the site`);
            continue;
          }
          if (!existsSync(page)) {
            problems.push(`${address}: no page at ${to}`);
            continue;
          }
          const html = readFileSync(page, 'utf8');
          for (const heading of Object.values(headings)) {
            if (!html.includes(` id="${heading}"`)) {
              problems.push(`${address}: no heading #${heading} on ${to}`);
            }
          }
          await mkdir(path.dirname(file), { recursive: true });
          await writeFile(file, redirectPage(config, to, headings));
        }
        if (problems.length > 0) {
          throw new Error(`src/old-addresses.json:\n  ${problems.join('\n  ')}`);
        }
        logger.info(`${Object.keys(old).length} old addresses lead to their pages`);
      },
    },
  };
}

function redirectPage({ base, site }, to, headings) {
  const url = `${base.replace(/\/?$/, '/')}${to}`;
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>This page has moved</title>
<meta name="robots" content="noindex">
<link rel="canonical" href="${new URL(url, site)}">
<script>
const headings = ${JSON.stringify(headings)};
const heading = location.hash.slice(1);
location.replace('${url}' + location.search + (heading && '#' + (headings[heading] ?? heading)));
</script>
<noscript><meta http-equiv="refresh" content="0; url=${url}"></noscript>
</head>
<body><p>This page has moved to <a href="${url}">${new URL(url, site)}</a>.</p></body>
</html>
`;
}
