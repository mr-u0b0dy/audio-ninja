import type { PhoneMic } from './usePhoneMic';

const PROBLEMS: Record<NonNullable<PhoneMic['problem']>, string> = {
  refused: 'Android doesn’t let Audio Ninja use the microphone.',
  lost: 'The phone can’t reach the daemon with its microphone. Check the Wi-Fi, and try again.',
  old_daemon: 'That needs a newer Audio Ninja on the computer.',
  left: 'The app has to stay open until all is measured.',
  unused: 'The phone has stopped listening, because nothing was measured.',
  failed: 'The phone’s microphone didn’t work. Try again.',
};

/** Before a measurement with the phone: time to put it down, or why that isn't possible. */
export function PhoneWait({
  phone: { step, seconds, problem, cancel, openSettings },
  children: place,
}: {
  phone: PhoneMic;
  /** Where the phone goes. */
  children: string;
}) {
  if (step === 'off') {
    return problem ? (
      <div className="calibrate-note" role="alert">
        <strong>Nothing was measured.</strong> {PROBLEMS[problem]}
        {problem === 'refused' ? (
          <button type="button" className="button" onClick={openSettings}>
            Open Android’s settings
          </button>
        ) : null}
      </div>
    ) : null;
  }
  const isPlacing = step === 'putting down';
  return (
    <div className="calibrate-note">
      {/* Said once, not every second. */}
      <div role="status">
        {step === 'connecting' ? (
          'Getting the microphone ready…'
        ) : isPlacing ? (
          <>
            <strong>Put the phone {place}, and step back.</strong> Leave the app open.
          </>
        ) : (
          'Starting…'
        )}
      </div>
      {isPlacing ? (
        <p className="tabular" role="timer">
          Measuring starts in {seconds} s.
        </p>
      ) : null}
      {step === 'starting' ? null : (
        <button type="button" className="button" onClick={cancel}>
          Cancel
        </button>
      )}
    </div>
  );
}
