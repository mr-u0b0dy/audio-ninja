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
