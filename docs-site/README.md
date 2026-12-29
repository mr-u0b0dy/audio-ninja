# Audio Ninja documentation site

The pages at <https://mr-u0b0dy.github.io/audio-ninja/>, built with [Astro](https://astro.build) and
[Starlight](https://starlight.astro.build). It looks like the app: its colours, font and shapes are the
[UI spec](src/content/docs/design/ui-spec.md)'s "Daylight plan".

## Work on it

You need Node.js 22.23.4 or later.

```bash
cd docs-site
npm ci
npm run dev       # http://localhost:4321/audio-ninja/, follows your changes
npm run build     # the site, in dist/; stops on a broken link
npm run preview   # serves dist/, with search
npm run lint      # markdownlint, and that the roadmap and the API reference match their sources
```

`npm test` opens the built site in a browser. It checks every page for accessibility problems in both
themes and for room on a phone, then search, old addresses and Lighthouse scores. The first time, get the
browser with `npx playwright install --only-shell chromium`.

## Where things are

```text
docs-site/
├── astro.config.mjs        Settings and the sidebar
├── public/                 Files served as they are: favicon, design mockups
├── tests/                  Checks of the built site (npm test)
└── src/
    ├── content/docs/       The pages, a folder per section. A file's path is its address:
    │                       speakers/dlna.md is /speakers/dlna/
    ├── components/         The homepage's top with the room plan, the footer, the page's head, and the
    │                       list of preset layouts, made from crates/core/presets/layouts.toml
    ├── styles/theme.css    The app's look, given to Starlight
    ├── old-addresses.json  Addresses pages used to have, and where they lead now
    └── plugins/            Links between files, and the pages at old addresses
```

## Write a page

[Write documentation](src/content/docs/developers/writing-docs.md) is the style guide: what goes in which section, how
pages are worded, and how they show what is tested and what is only planned.

1. Copy the template that fits from `src/content/docs/developers/` (`_template-….md`) into the section's folder, and
   change its title:

   ```markdown
   ---
   title: Network speakers
   ---
   ```

   The title is the page's top heading, so start the text without one. A file whose name starts with `_` isn't a page.
2. Add it to `sidebar` in `astro.config.mjs`, with `badge: planned` if it only says what is planned.
3. Run `npm run build` and `npm run lint`. CI runs both, and a broken link or a lint error stops the merge.

**Links** go to the file, so they also work on GitHub: `[Loudness](../sound/loudness.md#measuring-a-file)`. The
build turns them into addresses of the site. A link to any other file of the repository, such as
`../../../../../CHANGELOG.md`, leads to that file on GitHub.

**Notes** are `:::note`, `:::tip`, `:::caution` and `:::danger`, with a title if you like:

```markdown
:::caution[Experimental]
Tested in simulation only.
:::
```

**When you move, rename or remove a page**, keep its old address working: in `src/old-addresses.json`, change `to`
where it names the page, and add the address it had (`speakers/dlna/index.html`). List a heading under
`headings` when its name changes or it goes to another page. The build checks that every page and heading in the list exists.

## The roadmap page

`src/content/docs/todo/index.md` takes the status of each row from the table in
`.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`. After changing that table, run `npm run roadmap`. A new item
needs a row, written for people who don't know the plan.

## Reference pages

Parts of these pages are written by programs, between two comments. Write what comes before and after them by hand,
and never between them.

| Page | Comes from | Write it again with |
|---|---|---|
| `api/reference.md` | `crates/daemon/openapi.yaml` | `npm run api-reference` |
| `reference/command-line.md` | The commands of `audio-ninja` | `UPDATE_DOCS=1 cargo test -p audio-ninja-cli command_line_page` |
| `reference/configuration.md` | The options of `audio-ninja-daemon` | `UPDATE_DOCS=1 cargo test -p audio-ninja-daemon settings_page` |

A new endpoint needs a heading in `api/reference.md`: `` ### `GET /status` ``. The lint fails until it has one, and
`cargo test` fails while the other two differ from the programs. It also reads the example of a setup file.

## Look

The colours and the font are written in one place, the app's `crates/gui/ui/src/styles/tokens.css` and
`fonts.css`. `src/styles/theme.css` imports both and gives them to Starlight's own variables, for the light and
the dark theme at once. Change a colour in the app and the site follows. Use the variables, never a colour's
value.

`public/favicon.png` (64 px) and `src/assets/logo.webp` (96 px) are smaller copies of `assets/logo.png`.

## Publishing

The Docs Site job in `.github/workflows/ci.yml` builds and checks the site on every pull request that changes
it. When a change reaches `main`, Deploy to GitHub Pages publishes it. The repository's Pages source is
"GitHub Actions".

## License

Apache 2.0, like the rest of Audio Ninja.
