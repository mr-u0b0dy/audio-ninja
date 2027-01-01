import { useEffect } from 'react';

import { phoneApp } from '../phone';
import type { PhoneBridge } from '../phone';
import { describeState, useSpeaker } from '../views/room/phoneSpeaker';
import { HoldButton } from './HoldButton';
import { Needs } from './Needs';
import { leave, useStayDetails } from './stay';
import './spare-phone.css';

/** All that a spare phone shows that stays a speaker. */
export function SpeakerScreen() {
  const phone = phoneApp();
  return phone ? <Screen phone={phone} /> : null;
}

function Screen({ phone }: { phone: PhoneBridge }) {
  const stay = useStayDetails();
  const { now } = useSpeaker(phone);
  // Drawn anew each second, with what `stay` has.
  const network = phone.network();
  useEffect(() => {
    document.title = 'Speaker · Audio Ninja';
  }, []);

  const isCut = now.state !== 'playing' && now.state !== 'waiting';
  const state =
    isCut && network === 'offline'
      ? 'No Wi-Fi. It plays again once the Wi-Fi is back.'
      : isCut && network === 'blocked'
        ? 'Android keeps Audio Ninja off your home network.'
        : now.state === 'off' || (now.state === 'connecting' && !now.error)
          ? 'Looking for the computer. It keeps trying by itself.'
          : describeState(now);
  return (
    <main className="speaker-screen">
      <div className="speaker-screen__what">
        <p className="speaker-screen__name">{stay.name}</p>
        <h1>{stay.mode === 'stereo_zone' ? 'Stereo' : (stay.speaker ?? 'Speaker')}</h1>
        <p className="speaker-screen__state" role="status">
          {state}
        </p>
        {isCut && network === 'blocked' ? (
          <button
            type="button"
            className="button"
            onClick={() => {
              phone.openSettings();
            }}
          >
            Open Android’s settings
          </button>
        ) : null}
      </div>
      <Needs now={stay} />
      <HoldButton onHeld={leave}>Hold to stop being a speaker</HoldButton>
    </main>
  );
}
