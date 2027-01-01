# Plan: K5 a spare phone that stays a speaker

- **Card**: K5 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/K5-spare-phone-speaker`

## Steps

1. Read what Android 10 to 17 allow an app after a restart of the phone, in the background and while the phone sleeps.
2. Keep what the phone plays, start it again in the way that each version allows, and ask for a tap where none does.
3. The service of K4, without the ends it has for a phone that someone carries: silence, unplugged headphones, another
   app, a swipe.
4. In the app: one form under Room, which lists what Android still has to allow and why, and one screen for the speaker,
   left by holding a button.
5. Tests on emulated phones with Android 10, 16 and 17: a real restart, no network, no daemon, deep sleep, and the app killed.

## Not in K5

How full the battery is (C12). Finding a computer whose address has changed. Starting before someone has typed the PIN.
