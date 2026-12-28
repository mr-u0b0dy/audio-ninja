import { readFileSync } from 'node:fs';

import { satteri } from '@astrojs/markdown-satteri';
import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';
import linksValidator from 'starlight-links-validator';

import { fileLinks } from './src/plugins/file-links.mjs';
import { oldAddresses } from './src/plugins/old-addresses.mjs';
import { taskLists } from './src/plugins/task-lists.mjs';

const base = '/audio-ninja/';
const repository = 'https://github.com/mr-u0b0dy/audio-ninja';

// The app's colours, for the two places that can't use its CSS custom properties.
const tokens = readFileSync(
  new URL('../crates/gui/ui/src/styles/tokens.css', import.meta.url),
  'utf8',
);
function colour(theme, name) {
  const block = tokens.slice(tokens.indexOf(`:root[data-theme='${theme}']`));
  return new RegExp(`--${name}:\\s*(#[0-9a-f]{6})`, 'i').exec(block)[1];
}

const themeColor = (theme) => ({
  tag: 'meta',
  attrs: {
    name: 'theme-color',
    media: `(prefers-color-scheme: ${theme})`,
    content: colour(theme, 'ground'),
  },
});

export default defineConfig({
  site: 'https://mr-u0b0dy.github.io',
  base,
  markdown: {
    processor: satteri({
      mdastPlugins: [fileLinks({ base, repository })],
      hastPlugins: [taskLists],
      // Text stays as written: no curly quotes, and "--" stays an option.
      features: { smartPunctuation: false },
    }),
  },
  // The app's colours and font come from crates/gui/ui (src/styles/theme.css).
  vite: { server: { fs: { allow: ['..'] } } },
  integrations: [
    starlight({
      title: 'Audio Ninja',
      description: 'Wireless Immersive Audio Platform with IAMF Support',
      logo: { src: './src/assets/logo.webp', alt: '' },
      favicon: '/favicon.png',
      head: [themeColor('light'), themeColor('dark')],
      social: [{ icon: 'github', label: 'GitHub', href: repository }],
      editLink: { baseUrl: `${repository}/edit/main/docs-site/` },
      customCss: ['./src/styles/theme.css'],
      components: {
        Footer: './src/components/Footer.astro',
        Head: './src/components/Head.astro',
        Hero: './src/components/Hero.astro',
      },
      expressiveCode: {
        themes: ['github-dark', 'github-light'],
        // Before the check that raises each colour's contrast with the background.
        customizeTheme: (theme) => {
          theme.bg = colour(theme.type, 'panel');
          theme.colors['editor.background'] = theme.bg;
        },
        defaultProps: { frame: 'none' },
        styleOverrides: {
          borderColor: 'var(--line)',
          borderRadius: 'var(--radius-row)',
          codeFontSize: 'var(--sl-text-sm)',
          frames: { frameBoxShadowCssValue: 'none' },
        },
      },
      plugins: [linksValidator()],
      sidebar: [
        {
          label: 'Getting started',
          items: [
            { label: 'Overview', slug: 'guide' },
            { label: 'Quick start', slug: 'guide/quick-start' },
            { label: 'Installation', slug: 'guide/installation' },
            { label: 'Configuration', slug: 'guide/configuration' },
            { label: 'Preset layouts', slug: 'guide/preset-layouts' },
            { label: 'Saved layouts', slug: 'guide/saved-layouts' },
            { label: 'Snapcast speakers', slug: 'guide/snapcast' },
            { label: 'Network speakers', slug: 'guide/network-speakers' },
            { label: 'Sendspin players', slug: 'guide/sendspin' },
            { label: 'AES67 stream', slug: 'guide/aes67' },
            { label: 'HTTP audio streams', slug: 'guide/http-stream' },
            { label: 'Internet radio and the queue', slug: 'guide/streams-and-queue' },
            { label: 'Music library and uploads', slug: 'guide/music-library' },
            { label: 'DLNA and Sonos speakers', slug: 'guide/dlna' },
            { label: 'Google Cast speakers', slug: 'guide/google-cast' },
            { label: 'Bluetooth speakers', slug: 'guide/bluetooth' },
            { label: 'Play from your phone', slug: 'guide/receivers' },
            { label: 'Music Assistant and Snapcast', slug: 'guide/music-servers' },
            { label: 'Home Assistant', slug: 'guide/home-assistant' },
            { label: 'Live input', slug: 'guide/live-input' },
            { label: 'Command line and terminal UI', slug: 'guide/cli-tui' },
            { label: 'Terminal UI features', slug: 'guide/tui' },
            { label: 'The app', slug: 'guide/gui-quick-reference' },
          ],
        },
        {
          label: 'Spatial audio',
          items: [
            { label: 'Overview', slug: 'spatial/overview' },
            { label: 'Any mix on any room', slug: 'spatial/position' },
            { label: 'VBAP', slug: 'spatial/vbap' },
            { label: 'Ambisonics (HOA)', slug: 'spatial/hoa' },
            { label: 'Headphones (HRTF)', slug: 'spatial/hrtf' },
            { label: 'Comparison', slug: 'spatial/comparison' },
          ],
        },
        {
          label: 'Audio processing',
          items: [
            { label: 'Loudness', slug: 'processing/loudness' },
            { label: 'Dynamic range control', slug: 'processing/drc' },
            { label: 'Room calibration', slug: 'processing/calibration' },
            { label: 'Bass management', slug: 'processing/bass_management' },
            { label: 'Sync', slug: 'processing/sync' },
            { label: 'Audio codecs', slug: 'processing/codecs' },
            { label: 'IAMF', slug: 'processing/iamf' },
            { label: 'Firmware updates', slug: 'processing/firmware_update' },
          ],
        },
        {
          label: 'API and integration',
          items: [
            { label: 'Overview', slug: 'api' },
            { label: 'API reference', slug: 'api/reference' },
            { label: 'Live events', slug: 'api/events' },
            { label: 'Usage examples', slug: 'api/api_usage' },
            { label: 'Daemon workflow', slug: 'api/daemon_workflow' },
            { label: 'Release process', slug: 'api/release' },
          ],
        },
        {
          label: 'App design',
          items: [
            { label: 'Overview', slug: 'design' },
            { label: 'UI spec', slug: 'design/ui-spec' },
          ],
        },
        { label: 'Roadmap', slug: 'todo' },
        { label: 'Legal', slug: 'legal' },
      ],
    }),
    oldAddresses(),
  ],
});
