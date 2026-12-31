import { defineConfig } from '@playwright/test';

/**
 * Tests of the Android app (`e2e-android/`): the installed app on a phone or an emulator that `adb`
 * sees, on a real daemon that plays to nowhere. `npm run e2e:android` runs them.
 */
export default defineConfig({
  testDir: 'e2e-android',
  outputDir: 'e2e-android-results',
  // One phone.
  workers: 1,
  forbidOnly: Boolean(process.env.CI),
  // An emulator is slow.
  timeout: 180_000,
  expect: { timeout: 20_000 },
  reporter: process.env.CI ? [['github'], ['list']] : 'list',
});
