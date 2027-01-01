import { phoneApp } from '../phone';
import type { PhoneStay } from '../phone';

interface Need {
  title: string;
  why: string;
  /** What a press lets Android ask or show. */
  button?: string;
  onPress?: () => void;
}

/** What someone should still change, so that the phone plays on with nobody near it. */
export function needs(now: PhoneStay): Need[] {
  const phone = phoneApp();
  const all: (Need | false)[] = [
    !now.runs_in_the_dark && {
      title: 'Let it play while the phone sleeps',
      why: 'To save the battery, Android cuts off the sound some time after the screen is off.',
      button: 'Allow it',
      onPress: () => phone?.allowInTheDark(),
    },
    !now.starts_by_itself && {
      title: 'Let it start after a restart',
      why: 'This Android lets an app start playing by itself only if it may appear on top of others. If the switch for Audio Ninja is grey, open the app’s page in Android’s settings, press ⋮ and then “Allow restricted settings”.',
      button: 'Open the switch',
      onPress: () => phone?.allowOpening(),
    },
    now.locked && {
      title: 'Turn off the PIN or pattern',
      why: 'After a restart, Android starts no app until someone has typed it.',
    },
    !now.charging && {
      title: 'Keep it on a charger',
      why: 'The phone and its Wi-Fi stay awake, which takes a lot of battery.',
    },
  ];
  return all.filter((need) => need !== false);
}
