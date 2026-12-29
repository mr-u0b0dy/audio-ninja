import { existsSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const DOCS_SITE = fileURLToPath(new URL('../../', import.meta.url));
const REPOSITORY = path.resolve(DOCS_SITE, '..');
const PAGES = path.join(DOCS_SITE, 'src/content/docs');
const PUBLIC = path.join(DOCS_SITE, 'public');

/**
 * Pages link to files, as in `[Loudness](../processing/loudness.md#target)`, so that the links also
 * work on GitHub and in an editor. This gives each one its address on the site: another page, a
 * file in `public/`, or for any other file of the repository its page on GitHub. A link to a file
 * that doesn't exist stops the build. starlight-links-validator checks the headings.
 */
export function fileLinks({ base, repository }) {
  function address(url, from) {
    if (/^([a-z][a-z\d+.-]*:|\/|#)/i.test(url)) return undefined;
    const [, file, rest] = /^([^?#]*)(.*)$/s.exec(url);
    const target = path.resolve(path.dirname(from), decodeURI(file));
    if (!existsSync(target)) {
      throw new Error(`${path.relative(REPOSITORY, from)} links to a missing file: ${url}`);
    }
    const inside = (folder) => target.startsWith(folder + path.sep);
    const relativeTo = (folder) => path.relative(folder, target).split(path.sep).join('/');
    // A file whose name starts with an underscore isn't a page (the templates).
    if (inside(PAGES) && !path.basename(target).startsWith('_')) {
      const page = relativeTo(PAGES).replace(/(^|\/)index\.mdx?$/, '$1').replace(/\.mdx?$/, '/');
      return base + page + rest;
    }
    if (inside(PUBLIC)) return base + relativeTo(PUBLIC) + rest;
    return `${repository}/blob/main/${relativeTo(REPOSITORY)}${rest}`;
  }

  return ({ fileURL }) => {
    if (!fileURL) return;
    const from = fileURLToPath(fileURL);
    const visit = (node, ctx) => {
      const url = address(node.url, from);
      if (url) ctx.setProperty(node, 'url', url);
    };
    return { name: 'file-links', link: visit, definition: visit };
  };
}
