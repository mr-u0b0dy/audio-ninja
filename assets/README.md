# Audio Ninja Assets

This directory contains visual assets for the Audio Ninja project.

## Images

### `logo.png`
- **Dimensions**: 1776 × 1776 px
- **Format**: PNG with transparency (RGBA)
- **File Size**: 3.8 MB
- **Purpose**: Application logo/icon (square format)
- **Usage**: 
  - Docs site logo and favicon (smaller copies: `docs-site/src/assets/logo.webp`, `docs-site/public/favicon.png`)
  - Website branding
  - Source for the app icons in `crates/gui/icons/` (regenerate with `make icons`)

### `github/banner-light.svg` and `github/banner-dark.svg`
- **Dimensions**: 1200 × 460, sharp at any size
- **File Size**: 6 KB each
- **Purpose**: The top of README.md, for GitHub's light and dark themes. The colours are the app's

### `github/app-*.png` and `github/phone-*.png`
- **Dimensions**: 2560 × 1520 px for the computer, 780 × 1688 px for the phone
- **File Size**: about 225 KB for the computer, 110 KB for the phone
- **Purpose**: The app in README.md, light and dark, while it plays. The phone is the app in a browser window
  of a phone's size
- **Take them again** when the app looks different. It needs `ffmpeg`, and what `make ui-e2e` builds:

  ```bash
  cd crates/gui/ui
  README_PICTURES=1 npx playwright test readme
  ```

### `github/banner.png`
- **Dimensions**: 1200 × 598 px
- **Format**: PNG (RGB)
- **File Size**: 1.0 MB
- **Purpose**: The first banner. README.md no longer uses it

## Where everything comes from

Every image, font and sound in the repository, and its licence. Add a line here with a new one.

| Files | Where from | Licence |
|-------|------------|---------|
| `assets/logo.png` and its small copies in `docs-site/` | Made with an AI image tool and added by the maintainer on 2026-01-01 (confirmed 2026-12-29) | the project's own artwork. The maintainer thinks the tool was Gemini, but isn't sure (2026-12-30). [Google's terms](https://policies.google.com/terms) claim no ownership of what it makes |
| `assets/github/banner.png` | Made with an AI image tool and added by the maintainer on 2026-01-01 (confirmed 2026-12-29) | the project's own artwork. The maintainer thinks the tool was Gemini, but isn't sure (2026-12-30). [Google's terms](https://policies.google.com/terms) claim no ownership of what it makes |
| `assets/github/banner-light.svg`, `banner-dark.svg` | Drawn in code for this project. The letters are the shapes of Schibsted Grotesk (see below) | Apache-2.0; the letters OFL-1.1 |
| `assets/github/app-*.png`, `phone-*.png` | Pictures of the app, taken by `crates/gui/ui/e2e/readme.spec.ts`. The music, its names and its cover are made up there | Apache-2.0 |
| `crates/gui/icons/` | Made from `assets/logo.png` by `make icons` | as the logo |
| Icons in the app (`crates/gui/ui/src/components/Icon.tsx`) | Drawn in code for this project | Apache-2.0 |
| `crates/gui/ui/src/assets/fonts/` | Schibsted Grotesk, from the `@fontsource-variable/schibsted-grotesk` package | SIL Open Font License 1.1 (`OFL.txt` next to it) |
| `crates/gui/ui/e2e/screenshots/` | Pictures of the app, taken by its tests | Apache-2.0 |
| `docs-site/public/design/mockups/` | Made for this project. They load the font from Google Fonts | Apache-2.0 |
| `crates/core/tests/fixtures/` | Test tones and a blue square, generated: see its README | Apache-2.0 |
| `crates/iamf/tests/data/`, `crates/core/tests/data/iamf/` | AOM's IAMF test files, from libiamf v2.0.1 | BSD-3-Clause-Clear, in `NOTICE` |

## Deployment

Images are deployed to:
- **Docs site**: `docs-site/src/assets/logo.webp` (96 px) and `docs-site/public/favicon.png` (64 px)
- **Repository Assets**: `assets/` - Source directory
- **README**: Referenced directly from `assets/`

## Guidelines

- **Logo**: Use for square icon placements, app headers, documentation
- **Banner**: Use for wide banner placements (GitHub, website headers)
- **Formats**: PNG with transparency for versatile background integration
- **File Sizes**: Consider optimization if file sizes increase

## Usage Examples

### In Markdown (README)
```markdown
![Audio Ninja Logo](assets/logo.png)
```

### In the docs site (`docs-site/astro.config.mjs`)
```javascript
logo: { src: './src/assets/logo.webp', alt: '' },
favicon: '/favicon.png',
```

### In HTML
```html
<img src="/logo.png" alt="Audio Ninja Logo" />
<img src="/banner.png" alt="GitHub Banner" />
```
