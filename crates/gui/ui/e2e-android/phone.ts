/** The phone that `adb` sees, and the app on it. */
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { _android, expect } from '@playwright/test';
import type { AndroidDevice, Page } from '@playwright/test';

import type { PhoneMicrophone, PhoneSpeaker } from '../src/phone';
import { announcement, qrPicture } from './pictures';

export const APP = 'io.github.mr_u0b0dy.audioninja';
const APK =
  process.env.AUDIO_NINJA_APK ??
  fileURLToPath(
    new URL('../../../../target/android/audio-ninja-android-test.apk', import.meta.url),
  );
const PIN = '1357';
/** One of those that are kept for films. */
const NUMBER = '5550100';
/** What `dumpsys window` says of the lock screen, from version to version. */
const LOCKED = /(isKeyguardShowing|mKeyguardShowing|\bshowing|mShowingLockscreen)=true/;
const PICTURES = fileURLToPath(new URL('../e2e-android-results/pictures', import.meta.url));

/** What Android has of the app's media session: `dumpsys media_session`. */
export interface Session {
  active: boolean;
  /** Of Android's numbers. */
  state: 'none' | 'paused' | 'playing' | 'connecting' | 'other';
  /** Title, artist and album. */
  title: string;
  /** The step of the volume keys, of 30. */
  volume: number;
}

type Place = [x: number, y: number];

export class Phone {
  private constructor(private device: AndroidDevice) {}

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
    await this.calm();
    // The screen goes dark only when a test says so.
    await this.shell('svc power stayon true');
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

  /**
   * Runs `script` in the page, whatever its WebView: Playwright knows no old ones. The answer has
   * to be a text.
   */
  async evaluate(script: string): Promise<string> {
    const pid = (await this.shell(`pidof ${APP}`)).trim();
    const name = `localabstract:webview_devtools_remote_${pid}`;
    const port = execFileSync('adb', ['forward', 'tcp:0', name]).toString().trim();
    try {
      const pages = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()) as {
        webSocketDebuggerUrl: string;
      }[];
      const socket = new WebSocket(pages[0]?.webSocketDebuggerUrl ?? '');
      await new Promise((opened, failed) => {
        socket.onopen = opened;
        socket.onerror = failed;
      });
      const answer = new Promise<string>((done) => {
        socket.onmessage = ({ data }) => {
          done(String(data));
        };
      });
      socket.send(
        JSON.stringify({ id: 1, method: 'Runtime.evaluate', params: { expression: script } }),
      );
      const { result } = JSON.parse(await answer) as { result: { result: { value?: unknown } } };
      socket.close();
      return String(result.result.value);
    } finally {
      execFileSync('adb', ['forward', '--remove', `tcp:${port}`]);
    }
  }

  /** The app's media session, or null if there is none or nothing uses it. */
  async session(): Promise<Session | null> {
    const all = await this.shell('dumpsys media_session');
    // Each session starts with its tag, its app and its user.
    const ours = all.split(/\n(?=.*\(userId=\d+\))/).find((part) => part.includes(`${APP}/`));
    const read = (what: RegExp) => what.exec(ours ?? '')?.[1] ?? '';
    if (read(/\bactive=(\w+)/) !== 'true') return null;
    const states = { 0: 'none', 2: 'paused', 3: 'playing', 8: 'connecting' } as const;
    const state = Number(read(/\{state=(?:[A-Z_]+\()?(\d+)/));
    return {
      active: true,
      state: states[state as keyof typeof states] ?? 'other',
      title: read(/description=(.*)/).trim(),
      volume: Number(read(/\bcurrent=(\d+)/)),
    };
  }

  /** What the app says of the phone as a speaker. */
  async speaker(): Promise<PhoneSpeaker> {
    return JSON.parse(await this.evaluate('AudioNinjaAndroid.speaker()')) as PhoneSpeaker;
  }

  /** What the app says of the phone as a microphone. */
  async microphone(): Promise<PhoneMicrophone> {
    return JSON.parse(await this.evaluate('AudioNinjaAndroid.microphone()')) as PhoneMicrophone;
  }

  /** What Android itself has on who records now. */
  async recorders(): Promise<string> {
    const all = await this.shell('dumpsys audio');
    // Android 17 has other headings. After that comes who has recorded before.
    const now = all.split(/^(?:## RecordActivityMonitor|RecordActivityMonitor dump time)/m)[1];
    return now?.split(/recording activity received|### Recording Activity/i)[0] ?? 'no such part';
  }

  /** The step of the phone's own volume for music, as it is on its loudspeaker. */
  async ownVolume(): Promise<number> {
    const music = (await this.shell('dumpsys audio')).split('- STREAM_MUSIC:')[1] ?? '';
    const current = /Current:(.*)/.exec(music)?.[1] ?? '';
    // Until someone changes it, Android 10 has it for every output only.
    const own = /\(speaker\): (\d+)/.exec(current) ?? /\(default\): (\d+)/.exec(current);
    return Number(own?.[1]);
  }

  /** The titles of the app's notifications. */
  notices(): Promise<string[]> {
    return this.noticeParts('title');
  }

  /** What they say below. */
  noticeTexts(): Promise<string[]> {
    return this.noticeParts('text');
  }

  private async noticeParts(part: 'title' | 'text'): Promise<string[]> {
    const all = await this.shell('dumpsys notification --noredact');
    const words = new RegExp(`android\\.${part}=\\S+ \\((.*)\\)`);
    return all
      .split('NotificationRecord(')
      .filter((record) => /^\w+: pkg=(\S+)/.exec(record)?.[1] === APP)
      .flatMap((record) => words.exec(record)?.[1] ?? []);
  }

  /** Someone calls, until `hangUp`. */
  call(): void {
    execFileSync('adb', ['emu', 'gsm', 'call', NUMBER]);
  }

  hangUp(): void {
    execFileSync('adb', ['emu', 'gsm', 'cancel', NUMBER]);
  }

  /** What Android tells apps when headphones are unplugged. */
  async unplug(): Promise<void> {
    await this.shell('am broadcast -a android.media.AUDIO_BECOMING_NOISY');
  }

  /** Off and on again, which takes a minute or two. The app isn't opened. */
  async restart(): Promise<void> {
    // As the button on the screen does: `adb reboot` is quicker, and loses what Android hasn't saved.
    await this.shell('svc power reboot').catch(() => undefined);
    await this.device.close();
    execFileSync('adb', ['wait-for-disconnect'], { timeout: 60_000 });
    const isUp =
      'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 1; done; ' +
      'while ! pm path android > /dev/null 2>&1; do sleep 1; done';
    execFileSync('adb', ['wait-for-device', 'shell', isUp], { timeout: 300_000 });
    // As packaging/android/start-emulator.sh does, for what the tests look into.
    await expect(() => {
      execFileSync('adb', ['root']);
      execFileSync('adb', ['wait-for-device'], { timeout: 20_000 });
      expect(execFileSync('adb', ['shell', 'id', '-u']).toString().trim()).toBe('0');
    }).toPass({ timeout: 60_000 });
    const [device] = await _android.devices();
    if (!device) throw new Error('adb sees no phone any more');
    this.device = device;
  }

  /** What Android has on sound that it silenced because nobody saw the app start it. */
  async silenced(): Promise<string[]> {
    const all = `${await this.shell('dumpsys audio')}\n${await this.shell('logcat -d')}`;
    return all.split('\n').filter((line) => line.includes('AudioHardening') && line.includes(APP));
  }

  /** Every network off or on, as with a router that is gone. What `adb` uses stays. */
  async flightMode(on: boolean): Promise<void> {
    await this.shell(`cmd connectivity airplane-mode ${on ? 'enable' : 'disable'}`);
  }

  /** Lying still in the dark without a charger for a long time, or no longer. */
  async doze(on: boolean): Promise<void> {
    await this.shell(
      on
        ? 'dumpsys battery unplug; dumpsys deviceidle enable; dumpsys deviceidle force-idle'
        : 'dumpsys deviceidle unforce; dumpsys battery reset',
    );
  }

  /** How full Android believes its battery to be, or `null` for how it is. */
  async battery(percent: null): Promise<void>;
  async battery(percent: number, charging: boolean): Promise<void>;
  async battery(percent: number | null, charging = false): Promise<void> {
    await this.shell(
      percent === null
        ? 'dumpsys battery reset'
        : [
            'dumpsys battery unplug',
            ...(charging ? ['dumpsys battery set ac 1'] : []),
            // BATTERY_STATUS_CHARGING and BATTERY_STATUS_DISCHARGING.
            `dumpsys battery set status ${charging ? 2 : 3}`,
            `dumpsys battery set level ${percent}`,
          ].join('; '),
    );
  }

  async key(name: string): Promise<void> {
    await this.shell(`input keyevent KEYCODE_${name}`);
  }

  /** With a PIN, as most phones have: the screen off, and on again at the lock screen. */
  async lock(): Promise<void> {
    await this.shell(`locksettings set-pin ${PIN}`);
    await this.screenOff();
    await this.key('WAKEUP');
    await expect.poll(() => this.shell('dumpsys window')).toMatch(LOCKED);
  }

  /** With the power button, which locks at once. */
  async screenOff(): Promise<void> {
    await this.key('POWER');
    await expect.poll(() => this.shell('dumpsys power')).toMatch(/mWakefulness=(Asleep|Dozing)/);
  }

  /** With the PIN, which is gone then. The app is in front again. */
  async unlock(): Promise<void> {
    await expect(async () => {
      if (await this.isInFront()) return;
      await this.key('WAKEUP');
      await this.shell('wm dismiss-keyguard');
      await this.shell(`sleep 2; input text ${PIN}; input keyevent KEYCODE_ENTER; sleep 2`);
      expect(await this.isInFront()).toBe(true);
    }).toPass({ timeout: 60_000 });
    await this.shell(`locksettings clear --old ${PIN}`);
  }

  async isInFront(): Promise<boolean> {
    const activities = await this.shell('dumpsys activity activities');
    // A resumed app can still be under the lock screen.
    return (
      new RegExp(`(?<!Last)ResumedActivity.*${APP}/`).test(activities) &&
      !/isSleeping=true/.test(activities)
    );
  }

  /** What swiping the app away from the recent apps does. */
  async swipeAway(): Promise<void> {
    // Each part of the list is a stack, which newer versions call a root task, and what is in it.
    const list = (await this.shell('am stack list')).split(/^(?=\S*(?:Stack|RootTask) id=)/m);
    const id = / id=(\d+)/.exec(list.find((stack) => stack.includes(`: ${APP}/`)) ?? '')?.[1];
    if (!id) throw new Error(`no task of the app in: ${list.join('')}`);
    await this.shell(`am stack remove ${id}`);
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

  /** The texts of the system on the screen, such as a dialog's. None while something moves. */
  async screenText(): Promise<string> {
    const file = '/data/local/tmp/ui.xml';
    return this.shell(`rm -f ${file}; uiautomator dump ${file} > /dev/null; cat ${file}`);
  }

  /** Presses a button of the system, such as one that allows something. */
  async press(label: RegExp): Promise<void> {
    await expect(async () => {
      await this.calm();
      await this.tap(label);
    }).toPass({ timeout: 30_000 });
  }

  /** A slow emulator can think that Android itself hangs, and lay that over the app. */
  async calm(): Promise<void> {
    if (/isn('|&apos;)t responding/.test(await this.screenText())) {
      await this.tap(/^Wait$/);
      await expect.poll(() => this.screenText()).not.toMatch(/isn('|&apos;)t responding/);
    }
  }

  private async tap(label: RegExp): Promise<void> {
    await this.tapAt(await this.place(label));
  }

  /** Moves what is on the screen up. */
  async scroll(): Promise<void> {
    await this.shell('input swipe 540 1600 540 900 400');
  }

  /** Presses there, also while something moves: a progress bar does all the time. */
  async tapAt([x, y]: Place): Promise<void> {
    // As long as a finger stays.
    await this.shell(`input swipe ${x} ${y} ${x} ${y} 80`);
  }

  /** Where the button is, by its text or by what it says to a screen reader. */
  async place(label: RegExp): Promise<Place> {
    const nodes = (await this.screenText()).split('<node ').map((node) => ({
      node,
      text: / text="([^"]*)"/.exec(node)?.[1] ?? '',
      description: / content-desc="([^"]*)"/.exec(node)?.[1] ?? '',
    }));
    const button = nodes.find((n) => label.test(n.text) || label.test(n.description))?.node ?? '';
    const [left, top, right, bottom] = (
      /bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/.exec(button) ?? []
    )
      .slice(1)
      .map(Number);
    if (left === undefined || top === undefined || !right || !bottom) {
      const texts = nodes.map((n) => n.text || n.description).filter(Boolean);
      throw new Error(`no ${label} on the screen: ${texts.join(' | ')}`);
    }
    return [(left + right) / 2, (top + bottom) / 2];
  }

  /** Hangs a QR code in front of the emulator's camera: packaging/android/start-emulator.sh. */
  showToCamera(text: string): void {
    const picture = join(tmpdir(), 'audio-ninja-e2e-code.png');
    writeFileSync(picture, qrPicture(text));
    execFileSync('adb', ['emu', 'virtualscene-image', 'wall', picture]);
  }

  /** What the phone hears when a daemon announces itself. An emulator's Wi-Fi has no mDNS. */
  async announce(name: string, address: string): Promise<void> {
    const packet = announcement(name, address).toString('hex');
    await this.shell(`echo ${packet} | xxd -r -p | timeout 1 nc -u 224.0.0.251 5353`);
  }

  /** The app's files that have `text` in them. */
  async filesWith(text: string): Promise<string> {
    const files = `/data/data/${APP}`;
    // Fails where nobody may look, instead of finding nothing.
    expect(await this.shell(`ls ${files}`)).toContain('shared_prefs');
    return (await this.shell(`grep -rlF '${text}' ${files} || true`)).trim();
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
