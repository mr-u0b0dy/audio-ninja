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
  - README.md header
  - Website branding
  - Source for the app icons in `crates/gui/icons/` (regenerate with `make icons`)

### `github/banner.png`
- **Dimensions**: 1200 × 598 px
- **Format**: PNG (RGB)
- **File Size**: 1.0 MB
- **Purpose**: GitHub profile/repository banner (2:1 aspect ratio)
- **Usage**: 
  - GitHub profile background
  - Repository promotional material
  - Website header banner

## Where everything comes from

Every image, font and sound in the repository, and its licence. Add a line here with a new one.

| Files | Where from | Licence |
|-------|------------|---------|
| `assets/logo.png` and its small copies in `docs-site/` | Made with an AI image tool and added by the maintainer on 2026-01-01 (confirmed 2026-12-29) | the project's own artwork. The maintainer thinks the tool was Gemini, but isn't sure (2026-12-30). [Google's terms](https://policies.google.com/terms) claim no ownership of what it makes |
| `assets/github/banner.png` | Made with an AI image tool and added by the maintainer on 2026-01-01 (confirmed 2026-12-29) | the project's own artwork. The maintainer thinks the tool was Gemini, but isn't sure (2026-12-30). [Google's terms](https://policies.google.com/terms) claim no ownership of what it makes |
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
