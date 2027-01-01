import { useDaemonState, useDaemonStore } from '../api';
import type { DaemonState, Schemas } from '../api';
import { useSpeakerBatteries } from '../battery/useBatteries';
import { EmptyState } from '../components/EmptyState';
import { href } from '../shell/router';
import { useSpeakerLevels } from './levels';
import { RoomPlan } from './RoomPlan';
import type { RoomPlanProps, Zone } from './RoomPlan';

/** What a zone plays through, in everyday words. */
const KINDS: Partial<Record<Schemas['SinkInfo']['kind'], string>> = {
  dlna: 'DLNA',
  cast: 'Google Cast',
  http_stream: 'network stream',
};

/** The daemon's room: its layout and stereo zones, with live levels. */
export function LiveRoomPlan(
  props: Omit<RoomPlanProps, 'layout' | 'levels' | 'zones' | 'batteries'>,
) {
  const store = useDaemonStore();
  const layout = useDaemonState((s) => s.layout);
  const problem = useDaemonState((s) => s.problems.layout);
  const zoneIds = useDaemonState((s) => s.zones?.zones);
  const sinks = useDaemonState((s) => s.sinkList?.sinks);
  const levels = useSpeakerLevels();

  if (layout?.speakers.length) {
    // Their names come with the sinks; an id for a moment first would only flicker.
    const zones = (sinks ? zoneIds : [])?.map((id): Zone => {
      const sink = sinks?.find((s) => s.id === id);
      const kind = sink && KINDS[sink.kind];
      return {
        id,
        name: sink?.name ?? id,
        detail: kind ? `Stereo zone · ${kind}` : 'Stereo zone',
      };
    });
    return <Plan {...props} layout={layout} levels={levels} zones={zones} />;
  }
  if (problem) {
    return (
      <EmptyState
        title="Can't show the room"
        action={
          <button type="button" className="button" onClick={() => void store.refresh('layout')}>
            Try again
          </button>
        }
      >
        {problem.message}.
      </EmptyState>
    );
  }
  // Not read yet: nothing to say for the moment it takes.
  if (layout === undefined) return null;
  return (
    <EmptyState
      title="No speakers yet"
      action={
        <a className="button" href={href('room')}>
          Open Room
        </a>
      }
    >
      Choose a speaker layout to see your room here.
    </EmptyState>
  );
}

function Plan(props: RoomPlanProps & { layout: NonNullable<DaemonState['layout']> }) {
  return <RoomPlan {...props} batteries={useSpeakerBatteries(props.layout)} />;
}
