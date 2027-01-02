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

// Pages that only say what is planned (developers/writing-docs.md).
const planned = { text: 'Planned', variant: 'note' };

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
      description: 'Open-source software that plays music on the speakers you have as one surround system.',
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
      // Sections are closed until you are in them, so that all of them fit on the screen.
      sidebar: [
        {
          label: 'Get started',
          items: [
            { label: 'Overview', slug: 'get-started' },
            { label: 'Install', slug: 'get-started/install' },
            { label: 'Quick start', slug: 'get-started/quick-start' },
            { label: 'The app', slug: 'get-started/the-app' },
            { label: 'Phones and other computers', slug: 'get-started/phone-and-other-computers' },
            { label: 'In the background', slug: 'get-started/background-service' },
            { label: 'Update', slug: 'get-started/update' },
            { label: 'Command line setup', slug: 'get-started/from-the-command-line' },
          ],
        },
        {
          label: 'Listen',
          collapsed: true,
          items: [
            { label: 'Overview', slug: 'listen' },
            { label: 'Your music folders', slug: 'listen/music-library' },
            { label: 'Search your music', slug: 'listen/search' },
            { label: 'Send files', slug: 'listen/send-files' },
            { label: 'Internet radio', slug: 'listen/streams-and-queue' },
            { label: 'The play queue', slug: 'listen/queue' },
            { label: 'Playlists', slug: 'listen/playlists' },
            { label: 'Play from your phone', slug: 'listen/receivers' },
            { label: 'Music Assistant and Snapcast', slug: 'listen/music-servers' },
            { label: 'Live input', slug: 'listen/live-input' },
            { label: "The computer's sound", slug: 'listen/computer-sound' },
            { label: 'Audio formats', slug: 'listen/formats' },
            { label: 'IAMF', slug: 'processing/iamf' },
            { label: 'Spotify', slug: 'listen/spotify-connect' },
          ],
        },
        {
          label: 'Your room',
          collapsed: true,
          items: [
            { label: 'Overview', slug: 'room' },
            { label: 'Preset layouts', slug: 'room/preset-layouts' },
            { label: 'Save and share layouts', slug: 'room/saved-layouts' },
            { label: 'Set up the bass', slug: 'room/bass-management' },
            { label: 'Calibrate your room', slug: 'room/calibration' },
            { label: 'Measure positions', slug: 'room/measured-positions' },
            { label: 'Phone microphone', slug: 'room/phone-microphone' },
            { label: 'Your seat', slug: 'room/follow-the-listener' },
            { label: 'How any mix fits your room', slug: 'room/any-mix' },
            { label: 'Where the bass goes', slug: 'room/how-bass-works' },
            { label: 'How calibration works', slug: 'room/how-calibration-works' },
            { label: 'Layout files', slug: 'room/layout-file' },
            { label: 'Place automatically', slug: 'room/auto-place', badge: planned },
          ],
        },
        {
          label: 'Speakers',
          collapsed: true,
          items: [
            { label: 'Overview', slug: 'speakers' },
            { label: 'Wired speakers', slug: 'speakers/wired' },
            { label: 'Network speakers', slug: 'speakers/network-speakers' },
            { label: 'Snapcast', slug: 'speakers/snapcast' },
            { label: 'Sendspin', slug: 'speakers/sendspin' },
            { label: 'AES67', slug: 'speakers/aes67' },
            { label: 'Bluetooth', slug: 'speakers/bluetooth' },
            { label: 'DLNA and Sonos', slug: 'speakers/dlna' },
            { label: 'Google Cast', slug: 'speakers/google-cast' },
            { label: 'Any web player', slug: 'speakers/http-stream' },
            { label: 'What a stereo zone plays', slug: 'speakers/stereo-zones' },
            { label: 'How speakers stay in time', slug: 'speakers/sync' },
            { label: 'Measure sync', slug: 'speakers/measure-sync' },
            { label: 'Network protocols', slug: 'speakers/protocols' },
            { label: 'LE Audio', slug: 'speakers/le-audio' },
            { label: 'Auracast', slug: 'speakers/auracast' },
            { label: 'Raspberry Pi image', slug: 'speakers/raspberry-pi' },
            { label: 'ESP32 boards', slug: 'speakers/esp32' },
            { label: 'Your phone', slug: 'speakers/phone-as-speaker' },
            { label: 'A spare phone', slug: 'speakers/spare-phone' },
            { label: 'Battery levels', slug: 'speakers/battery' },
          ],
        },
        {
          label: 'Sound',
          collapsed: true,
          items: [
            { label: 'Overview', slug: 'sound' },
            { label: 'Play everything equally loud', slug: 'sound/loudness' },
            { label: 'Make quiet parts louder', slug: 'sound/drc' },
            { label: 'Change bass and treble', slug: 'sound/tone' },
            { label: 'Listen on headphones', slug: 'sound/headphones' },
            { label: 'Room noise', slug: 'sound/room-noise' },
            { label: 'Clean up a noisy input', slug: 'sound/clean-live-input' },
            { label: 'Cancel hum', slug: 'sound/anti-noise' },
            { label: 'What happens, in order', slug: 'sound/processing-order' },
            { label: 'How sound is placed', slug: 'sound/rendering' },
            { label: 'How headphone sound is made', slug: 'sound/headphone-model' },
            { label: 'Use the library', slug: 'sound/library' },
          ],
        },
        { label: 'Android app', slug: 'android' },
        {
          label: 'Home Assistant',
          collapsed: true,
          items: [
            { label: 'Connect it', slug: 'home-assistant' },
            { label: 'One media player', slug: 'home-assistant/media-player' },
            { label: 'Entities and MQTT topics', slug: 'home-assistant/entities-and-topics' },
          ],
        },
        {
          label: 'Reference',
          collapsed: true,
          items: [
            { label: 'Overview', slug: 'reference' },
            { label: 'Settings and the setup file', slug: 'reference/configuration' },
            { label: 'Command line', slug: 'reference/command-line' },
            { label: 'Terminal screens', slug: 'reference/terminal-ui' },
            { label: 'HTTP API', slug: 'api' },
            { label: 'API reference', slug: 'api/reference' },
            { label: 'Live events', slug: 'api/events' },
          ],
        },
        {
          label: 'Developers',
          collapsed: true,
          items: [
            { label: 'Overview', slug: 'developers' },
            { label: 'Write documentation', slug: 'developers/writing-docs' },
            { label: 'App design', slug: 'design' },
            { label: 'UI spec', slug: 'design/ui-spec' },
            { label: 'Release process', slug: 'developers/releasing' },
          ],
        },
        { label: 'Roadmap', slug: 'todo' },
        { label: 'Legal', slug: 'legal' },
      ],
    }),
    oldAddresses(),
  ],
});
