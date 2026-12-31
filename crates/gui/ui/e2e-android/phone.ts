/** The phone that `adb` sees, and the app on it. */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { _android, expect } from '@playwright/test';
import type { AndroidDevice, Page } from '@playwright/test';

const APP = 'io.github.mr_u0b0dy.audioninja';
const APK =
  process.env.AUDIO_NINJA_APK ??
  fileURLToPath(
    new URL('../../../../target/android/audio-ninja-android-test.apk', import.meta.url),
  );
const PICTURES = fileURLToPath(new URL('../e2e-android-results/pictures', import.meta.url));

export class Phone {
  private constructor(private readonly device: AndroidDevice) {}

  /** The first phone, with the app installed as on its first day. */
  static async find(): Promise<Phone> {
    const [device] = await _android.devices();
    if (!device) throw new Error('adb sees no phone');
    const phone = new Phone(device);
    await phone.shell(`pm uninstall ${APP}`);
    await device.installApk(APK);
    return phone;
  }

  async shell(command: string): Promise<string> {
    return (await this.device.shell(command)).toString();
  }

  /** Android's version as a number: 29 is Android 10. */
  async api(): Promise<number> {
    return Number(await this.shell('getprop ro.build.version.sdk'));
  }

  /** What the launcher does. */
  async launch(): Promise<void> {
    await this.shell(`monkey -p ${APP} -c android.intent.category.LAUNCHER 1`);
  }

  /** The page in the app. */
  async page(): Promise<Page> {
    const view = await this.device.webView({ pkg: APP });
    const page = await view.page();
    // Otherwise Playwright says "light", whatever Android has.
    await page.emulateMedia({ colorScheme: null });
    return page;
  }

  async stop(): Promise<void> {
    await this.shell(`am force-stop ${APP}`);
  }

  async back(): Promise<void> {
    await this.shell('input keyevent KEYCODE_BACK');
  }

  async dark(on: boolean): Promise<void> {
    await this.shell(`cmd uimode night ${on ? 'yes' : 'no'}`);
  }

  /** Whether typing brings up the keyboard on the screen, as on a phone without another one. */
  async showKeyboard(on: boolean): Promise<void> {
    await this.shell(`settings put secure show_ime_with_hard_keyboard ${on ? 1 : 0}`);
  }

  /** The texts of the system on the screen, such as a dialog's. */
  async screenText(): Promise<string> {
    return this.shell(
      'uiautomator dump /data/local/tmp/ui.xml > /dev/null; cat /data/local/tmp/ui.xml',
    );
  }

  /** The colour of the bars: the pixels in the corners, `rrggbb` at the top and at the bottom. */
  async barColours(): Promise<string[]> {
    // A header (width, height, format, colour space: 4 bytes each), then 4 bytes for each pixel.
    const screen = await this.device.shell('screencap');
    const width = screen.readUInt32LE(0);
    const height = screen.readUInt32LE(4);
    const at = (x: number, y: number) =>
      screen.subarray(16 + 4 * (y * width + x), 16 + 4 * (y * width + x) + 3).toString('hex');
    return [at(5, 5), at(5, height - 5)];
  }

  /** The whole screen with the system's bars, into the results. */
  async picture(name: string): Promise<void> {
    mkdirSync(PICTURES, { recursive: true });
    writeFileSync(join(PICTURES, `${name}.png`), await this.device.screenshot());
  }

  async close(): Promise<void> {
    await this.device.close();
  }
}

export { expect };
