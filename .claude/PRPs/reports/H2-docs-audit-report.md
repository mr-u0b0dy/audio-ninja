# Report: H2 last check of the docs

- **Plan**: [H2-docs-audit.plan.md](../plans/completed/H2-docs-audit.plan.md)
- **Branch**: `feat/H2-docs-audit`
- **Status**: built

## What was checked

All 84 pages of the site and the 5 templates, README, CONTRIBUTING, SECURITY, and the other 16 READMEs in the repository.

| What | How |
|---|---|
| Every page | Read from start to end, and against each other. Parts that programs write (commands, options, API calls) only where a page relies on them |
| 198 commands of `audio-ninja` in the pages, READMEs and changelog | Run on a daemon without sound. Each is one that the program knows. Those that need a device, a calibration or a file only got as far as asking for it |
| Names of buttons, and messages in quotation marks | Looked up in the source of the app, the daemon and the Android app, by a script. What it didn't find was looked at by hand |
| `openapi.yaml` | Every address of the program is in it, and the other way round. The answers of 46 calls compared with it |
| The examples on "Use the library", and the library's own | Built and run |
| Links | Within the site by its build, and those of the READMEs to the site |

## What changed for a reader

| Where | Was wrong | Now |
|---|---|---|
| Phones and other computers, Snapcast, Sendspin, AES67, DLNA, Google Cast, web players | "Start the daemon like this", in a terminal. After an installer or a package one runs already, so the second stops: the port is taken | Where to write the option instead, and one table of that file for each system |
| AES67 | The right to open the clock's ports has no effect on the service of the Linux packages, which then stops | The two lines that allow it |
| A spare phone, the phone as microphone | Send readers to the next download, which can't do it yet | The version that each needs |
| Twelve pages about something new | No word on the version | "0.2.0-rc.2 or newer" or "newer than 0.2.0-rc.2", with a link to [what that means](../../../docs-site/src/content/docs/get-started/update.md#which-version-a-page-is-about). Both stay true after the next release. The style guide asks for it |
| Centre the sound on your seat | "Planned" in the sidebar | Not any more |
| The app | Nothing on room noise, cleaning an input, batteries, this phone, where speakers stand, Auracast | There |
| Homepage, README | Nothing on phones as speakers, seats, the phone as microphone, Raspberry Pi images | There |
| Headphones | Only another computer as headphones | An Android phone too |
| Network speakers | No package for Arch, and nothing on the installers, which have the program | Both |
| Raspberry Pi | Test builds that are often gone | What to do without one |
| Live events, network protocols | No batteries; 150 ms for every speaker | Both |
| Roadmap, developers | A Windows installer still to come; "there hasn't been a release yet" | As it is |
| SECURITY | General advice, such as encryption that Audio Ninja doesn't have | What network speakers, broadcasts and microphones open, and to whom |
| CONTRIBUTING, examples of the library, Git hooks | A `docs/` folder, a setup script and three examples that don't exist, one of which didn't compile | What is there |
| `openapi.yaml`, `GET /config` | Seats, DLNA, Cast, room noise and Auracast missing | There |

## A fault of the program, not changed in this task

- **AES67 can't be used with the service of the Linux packages.** Its file has `NoNewPrivileges=yes`
  (`packaging/linux/daemon/audio-ninja-daemon.service`), so what `setcap` gives the program doesn't count. With
  `--aes67-dest` in `daemon.env` the whole daemon ends with an error, not only the stream. The page has a way
  around it.
  *Fixed on 2027-01-01: the restriction is gone from the service, and the test of the packages turns AES67 on.*

## Not checked

- Anything on real equipment, and how any of it sounds.
- **The way around that fault as a whole.** The fault was shown by running the program with and without that restriction.
  There was no systemd to try the service with the two lines.
- **Addresses outside the repository**: this computer can't reach most sites. They were not opened.
- What Windows, macOS and Android call their own settings.
- The steps for Home Assistant, Spotify Soloist, LE Audio and Raspberry Pi Imager: read only.
