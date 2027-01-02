import { useState } from 'react';

import { useDaemonState } from '../api';
import { ErrorBanner } from '../components/ErrorBanner';
import { View } from '../components/View';
import { DEFAULTS, isDefault } from '../sound/settings';
import { useProcessing } from '../sound/useProcessing';
import { AntiNoise } from './sound/AntiNoise';
import { ListeningMode } from './sound/ListeningMode';
import { LivePeak } from './sound/LivePeak';
import { RoomNoise } from './sound/RoomNoise';
import { SignalChain } from './sound/SignalChain';
import { ToneSection } from './sound/ToneSection';
import './sound/sound.css';

/** How everything sounds: a mode, or each step of the way by itself. */
export function Sound() {
  const [problem, setProblem] = useState<string | null>(null);
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const { settings, change } = useProcessing(setProblem);
  const controls = { change, disabled: !live, onProblem: setProblem };
  return (
    <>
      {problem ? (
        <ErrorBanner
          onDismiss={() => {
            setProblem(null);
          }}
        >
          {problem}
        </ErrorBanner>
      ) : null}
      <View
        title="Sound"
        actions={
          settings ? (
            <button
              type="button"
              className="button"
              disabled={!live || isDefault(settings)}
              onClick={() => {
                // The volume stays: a jump to full would be a shock.
                change(DEFAULTS);
              }}
            >
              Reset to defaults
            </button>
          ) : null
        }
      >
        {settings ? (
          <>
            <ListeningMode settings={settings} {...controls} />
            <ToneSection settings={settings} {...controls} />
            <SignalChain settings={settings} {...controls} />
            <RoomNoise disabled={!live} onProblem={setProblem} />
            <AntiNoise disabled={!live} onProblem={setProblem} />
            <LivePeak />
          </>
        ) : null}
      </View>
    </>
  );
}
