import { useDaemonState, useDaemonStore } from '../../api';
import type { Schemas } from '../../api';
import { phoneApp } from '../../phone';
import { useAction } from '../room/useAction';
import { isDesktopApp, openReleasePage } from '../sources/desktop';
import { CopyCode, Section, Switch } from './parts';

/** Whether a newer version is out, how to get it, and the daily check. Nothing installs itself. */
export function UpdatesSection() {
  const store = useDaemonStore();
  const live = useDaemonState((s) => s.connection.phase === 'live');
  const updates = useDaemonState((s) => s.updates);
  const action = useAction();
  // An older daemon doesn't send any.
  if (!updates) return null;
  const { available, latest, guidance, command, error } = updates;
  const enabled = live && !action.busy;

  return (
    <Section name="updates" title="Updates" action={action}>
      <div className="settings__steps" role="status">
        <p>
          {available ? <strong>{summary(updates)}</strong> : summary(updates)}
          {updates.checked_at_ms === null ? null : ` Checked ${when(updates.checked_at_ms)}.`}
        </p>
        {error === null ? null : (
          <p className="settings__problem">The last check didn’t work. {error}.</p>
        )}
      </div>
      {available && guidance ? <p>{guidance}</p> : null}
      {available && command ? <CopyCode text={command} what="command" /> : null}
      <div className="settings__buttons">
        {available && latest?.page.startsWith('https://') ? (
          <a
            className="button button--main"
            href={latest.page}
            target="_blank"
            rel="noreferrer"
            onClick={(event) => {
              // The apps have no tabs.
              const phone = phoneApp();
              if (!phone && !isDesktopApp()) return;
              event.preventDefault();
              const failed = () => {
                action.fail(`Couldn’t open a browser. The release page is ${latest.page}`);
              };
              if (!phone) void openReleasePage(latest.page).catch(failed);
              else if (!phone.openReleasePage(latest.page)) failed();
            }}
          >
            Open the release page
          </a>
        ) : null}
        <button
          type="button"
          className="button"
          disabled={!enabled}
          onClick={() =>
            void action.run('look for a newer version', () => store.api.post('/updates/check'))
          }
        >
          {action.busy ? 'Checking' : 'Check now'}
        </button>
      </div>
      <Switch
        label="Look for a newer version once a day"
        detail={
          updates.automatic_allowed
            ? 'The daemon asks GitHub. It says nothing about you or your setup, and installs nothing.'
            : 'This daemon was started with --no-update-check, so it looks only when you ask.'
        }
        checked={updates.automatic}
        disabled={!enabled || !updates.automatic_allowed}
        onChange={(automatic) =>
          void action.run('change that', () => store.api.post('/updates', { body: { automatic } }))
        }
      />
    </Section>
  );
}

function summary({ available, latest, current, checked_at_ms }: Schemas['Updates']): string {
  if (available && latest) return `Audio Ninja ${latest.version} is out. You have ${current}.`;
  if (latest) return `Audio Ninja ${current} is up to date.`;
  if (checked_at_ms !== null) return `You have ${current}. There is no release to update to yet.`;
  return `You have ${current}. Nobody has looked for a newer version yet.`;
}

function when(ms: number): string {
  return new Date(ms).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}
