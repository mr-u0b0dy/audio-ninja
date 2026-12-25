/** Which component each view is. Names and icons are in `navigation.ts`. */
import type { ComponentType } from 'react';

import { Calibrate } from '../views/Calibrate';
import { Health } from '../views/Health';
import { More } from '../views/More';
import { NowPlaying } from '../views/NowPlaying';
import { Room } from '../views/Room';
import { Settings } from '../views/Settings';
import { Sound } from '../views/Sound';
import { Sources } from '../views/Sources';
import type { ShellViewId } from './navigation';

export const VIEWS: Record<ShellViewId, ComponentType> = {
  'now-playing': NowPlaying,
  sources: Sources,
  room: Room,
  sound: Sound,
  calibrate: Calibrate,
  health: Health,
  settings: Settings,
  more: More,
};
