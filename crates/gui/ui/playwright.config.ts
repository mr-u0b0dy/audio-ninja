import { defineConfig } from '@playwright/test';

/**
 * End-to-end tests (`e2e/`): the built app in a real browser, on a real daemon that plays to
 * nowhere. `make ui-e2e` builds what they need and runs them.
 */
export default defineConfig({
  testDir: 'e2e',
  outputDir: 'e2e-results',
  // One picture for all systems: CI's Linux takes them (e2e/screenshots.spec.ts).
  snapshotPathTemplate: '{testDir}/screenshots/{arg}{ext}',
  // The daemons play in real time: more at once would only slow each other down.
  workers: 3,
  forbidOnly: Boolean(process.env.CI),
  timeout: 30_000,
  reporter: process.env.CI ? [['github'], ['list']] : 'list',
  expect: {
    toHaveScreenshot: { maxDiffPixels: 50 },
  },
  use: {
    browserName: 'chromium',
    viewport: { width: 1280, height: 800 },
    colorScheme: 'light',
    contextOptions: { reducedMotion: 'reduce' },
    locale: 'en-GB',
    timezoneId: 'UTC',
    trace: 'retain-on-failure',
  },
});
