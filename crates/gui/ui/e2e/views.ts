/** Every screen of the app that needs nothing pressed first: its address and its heading. */
export const SCREENS = {
  'now-playing': ['#/', 'Harbour lights'],
  sources: ['#/sources', 'Sources'],
  room: ['#/room', 'Room'],
  'edit-layout': ['#/room/edit', 'Edit layout'],
  sound: ['#/sound', 'Sound'],
  calibrate: ['#/calibrate', 'Calibrate'],
  health: ['#/health', 'Health'],
  settings: ['#/settings', 'Settings'],
  connect: ['#/connect', 'Connect to your speakers'],
  'first-run': ['#/first-run/speakers', 'Where should the sound come out?'],
  'first-run-listen': ['#/first-run/listen', 'Does the sound come from the right place?'],
  'first-run-play': ['#/first-run/play', 'Your speakers are ready'],
} as const;

/** The widths ui-spec.md names; `more` is a screen of the phone only. */
export const WIDTHS = {
  phone: { width: 390, height: 844 },
  tablet: { width: 820, height: 1180 },
  desktop: { width: 1280, height: 800 },
} as const;

export function screensAt(width: keyof typeof WIDTHS): [string, string, string][] {
  const screens = Object.entries(SCREENS).map(
    ([name, [address, heading]]): [string, string, string] => [name, address, heading],
  );
  return width === 'phone' ? [...screens, ['more', '#/more', 'More']] : screens;
}
