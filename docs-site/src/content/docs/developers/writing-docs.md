---
title: Write documentation
---

How every page of this site is written. Read it before you add or change one. How to build and check the site is in
[`docs-site/README.md`](../../../../README.md).

## Say only what is true

- **Check every claim** against the code or by running it: each number, option, name and answer. If you can't check it,
  leave it out.
- **Never describe a plan as if it existed.** A page for something planned uses the
  [template for planned features](_template-planned.md) and nothing else.
- **Real hardware counts only when somebody measured it** and a report says so. Until then, say "tested in simulation
  only".
- **Say what doesn't work** where a reader would expect that it does.

## Show the status

Every page about a feature starts with its status, right after the first paragraph. There are three:

```markdown
:::note[Status: works]
Measured on a Raspberry Pi 5 with a USB interface, in version 0.2.
:::

:::caution[Status: tested in simulation only]
Tested with a simulated device. It has not been tried on a real one yet.
:::

:::note[Planned]
This isn't built yet. It is task C10 on the [roadmap](../todo/index.md).
:::
```

Say in one or two sentences what was tested and with what. Features that make no sound, such as saved layouts, only need
the note when something about them is unfinished.

## Say which version it needs

The site is published with every merge, and people have the version that they downloaded. When you add something, write
on its page that it needs a version *newer than* the newest one in `CHANGELOG.md`, and link to what that means:

```markdown
- **Audio Ninja** [newer than 0.2.0-rc.2](../get-started/update.md#which-version-a-page-is-about).
```

That stays true after the next release, so nobody has to change it then. It goes under **What you need**, or beside the
step that needs it.

## One kind of page at a time

A reader comes to learn, to do something, to look something up or to understand. Each page does one of these. If yours
does two, make it two pages and link them.

| Kind | Answers | Title | Template |
|---|---|---|---|
| Get started | "How do I begin?" One path from nothing to a result, without choices | The result: "Quick start" | [`_template-get-started.md`](_template-get-started.md) |
| How-to | "How do I do this?" One task, with what you need, the steps and how to check | The task: "Add wired speakers" | [`_template-how-to.md`](_template-how-to.md) |
| Reference | "What exactly is…?" Complete, dry, in the order of the thing it describes | The thing: "Command line" | [`_template-reference.md`](_template-reference.md) |
| Explanation | "How does it work, and why?" No steps | The question: "How speakers stay in time" | [`_template-explanation.md`](_template-explanation.md) |

Generate reference from its source where you can, so that it can't be wrong. A list that is written by a program has a
check that fails when it is out of date, or is made when the site is built:

| Page | Comes from | How it is kept true |
|---|---|---|
| [Preset layouts](../room/preset-layouts.mdx) | `layouts.toml` | Made with every build of the site |
| [API reference](../api/reference.md) | `crates/daemon/openapi.yaml` | `npm run api-reference` writes it, `npm run lint` checks it |
| [Command line](../reference/command-line.md) | The commands of `audio-ninja` | A Rust test writes and checks it |
| [Settings](../reference/configuration.md) | The options of `audio-ninja-daemon` | A Rust test writes and checks it |
| [Roadmap](../todo/index.md), the statuses | The table in the plan | `npm run roadmap` writes them, `npm run lint` checks them |

[`docs-site/README.md`](../../../../README.md) has the commands. Never write inside a generated part: what the source
doesn't say goes before or after it.

## Where a page goes

A page's folder is its section, and the sections follow what people want to do.

| Section | Folder | For |
|---|---|---|
| Get started | `get-started/` | From nothing to the first sound, and the app |
| Listen | `listen/` | Everything that can play |
| Your room | `room/` | Layouts, subwoofers, calibration |
| Speakers | `speakers/` | Everything that sound can go to |
| Sound | `sound/` | Processing, headphones, noise |
| Android app | `android/` | The Android app |
| Home Assistant | `home-assistant.md`, `home-assistant/` | Audio Ninja in Home Assistant |
| Reference | `reference/`, `api/` | Complete lists |
| Developers | `developers/`, `design/` | Working on Audio Ninja |

`processing/iamf.md` belongs to Listen. It stays where it is because the code refers to it by that path.

Add the page to the sidebar in `docs-site/astro.config.mjs`, and to the table on its section's first page. When a planned
feature is built, fill its page instead of making a new one, take `badge: planned` off its sidebar entry, and move it out
of the "Planned" table. When you move or remove a page, keep its old address working: `docs-site/README.md` says how.

## Voice

- **Speak to one person**: "you", not "the user" or "users".
- **Plain words, short sentences, short paragraphs.** Explain a term the first time, or link to it.
- **Say what the reader will see**: "The tone comes from that speaker only."
- **Start with the point**, not with "This page describes".
- **Sentence case** in titles and headings: "Room calibration".
- **No selling**: not "powerful", "seamless", "professional" or "production ready". Say what it does.
- **No emoji** as decoration or in headings, and no words in capitals.
- **Call things by the names in the app**: Room, Sources, output, speaker, layout. Use the API's words, such as sink and
  route, only on pages about the command line and the API.
- **Write "Audio Ninja"** in text, and `audio-ninja` only for the command, files and addresses. There is one app: call it
  "the app".

## How-to pages

1. **What it is for**, in one or two sentences, then the status.
2. **What you need.**
3. **The steps**, in the app first, then on the command line. Number them if there is more than one way to go wrong.
4. **Check it worked**: something the reader can see or hear.
5. **If something is wrong**: "symptom → cause → fix", one line each.

[Add wired speakers](../speakers/wired.md) is an example.

## Commands and examples

- **Run every command you write**, on a daemon that makes no sound: `audio-ninja-daemon --output null --no-config`. Copy
  its real answer, and shorten it only with `…`.
- **A command must work when it is pasted.** Leave out the `$` in front, and put output in a block of its own.
- **CI doesn't run the examples.** The one it reads is the setup file under [Settings](../reference/configuration.md). When
  you change a command, look for it in these pages.
- Use the same example names everywhere: a daemon at `192.168.1.20`, and the speakers `FL`, `FR`, `SL` and `SR`.
- Give a code block its language: `bash`, `json`, `toml`, `text`.

## Pictures

- **Screenshots show the real app**, in the light theme. The app's own tests keep pictures of every screen up to date in
  `crates/gui/ui/e2e/screenshots/`: link to one of those instead of taking your own.
- **Describe what matters in the picture** in its alternative text.
- **Diagrams are text or SVG**, never a picture of text.

## Before you send it

```bash
cd docs-site
npm run lint
npm run build
```

Then read the page once as somebody who has never seen Audio Ninja.
