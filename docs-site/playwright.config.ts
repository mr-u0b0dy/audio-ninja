import { defineConfig } from '@playwright/test';

/** Checks of the built site in a real browser (`npm run build` first). */
const server = 'http://localhost:4330/audio-ninja/';

export default defineConfig({
  testDir: 'tests',
  outputDir: 'test-results',
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  reporter: process.env.CI ? [['github'], ['list']] : 'list',
  webServer: {
    command: 'npm run preview -- --port 4330',
    url: server,
    reuseExistingServer: !process.env.CI,
  },
  use: { baseURL: server, contextOptions: { reducedMotion: 'reduce' } },
  projects: [
    { name: 'pages', testIgnore: 'lighthouse.spec.ts' },
    // On its own, because it measures speed.
    { name: 'lighthouse', testMatch: 'lighthouse.spec.ts', dependencies: ['pages'], fullyParallel: false },
  ],
});
