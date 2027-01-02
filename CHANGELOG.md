# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Shuffle and repeat (roadmap D8)**: mix what is still to come in the play queue, and repeat the whole queue or one
  item. In the app, on the command line, in the API and in Home Assistant.
- **Playlists (roadmap D8)**: save the queue under a name and play it again, and add tracks from the music library to it.
  Each is a file beside the setup file. Uploads that are in a playlist are kept.
- **Search, artists and albums (roadmap D9)**: find music by title, artist, album or file name, and browse the music
  library by artist and album. What is found plays, is queued and goes into a playlist like a folder. In the app, on the
  command line and in the API. The music library is now the first thing in Sources.
- **Bass, treble and an equalizer (roadmap D10)**: for your taste, on everything that plays. In **Sound** in the app, with
  `audio-ninja tone` and in the API. They are apart from the room correction that calibration makes: neither changes the
  other, and the tone goes off and on again with one tick.
- **Songs without a gap (roadmap D11)**: in the play queue, one song goes straight into the next, so live albums and mixes
  play as they were recorded. Before, there was a pause of about 0.15 seconds. It needs no setting.
- What the daemon reads from the tags of your music is kept, so a large library isn't read again at every start.
- `audio-ninja queue` and `audio-ninja playlist`, and `audio-ninja library search`, `artists` and `albums`.
- The API has `POST /queue/mode`, the calls under `/playlists` and the event topic `playlists`. `GET /queue` also says
  `shuffle` and `repeat`.
- The settings at `/processing` have `tone`. A request without it sets the tone back to flat, as with the other settings.
- The API has `GET /library/search`, `/library/artists` and `/library/albums`. Their paths for artists and albums work
  wherever a library path does. Tracks also say `album_artist` and `disc_number`.

### Changed

- **The outputs keep their sample rate from one song of the queue to the next**, and the next song is converted to it.
  Only after a song below 44.1 kHz do they switch to a higher one by themselves.
- With the same loudness for every title, songs of one album that follow each other in the queue keep the loudness they
  have to each other.

### Fixed

- `.m4a` files played about 0.02 to 0.05 seconds of silence at the start and the end, which the encoder had put there.
  Their length is right to the sample now.

## [0.2.0-rc.2] - 2027-01-02

Open-source software that plays music on the speakers you have as one surround system. This is its second test version,
and the first with an app for Android and images for Raspberry Pi.

**New since 0.2.0-rc.1:**

- **An Android app** with the same screens as on the computer, for Android 10 and newer. Connect it by QR code, and control
  the music from the lock screen
- **Android phones as speakers**, in time with the others: your own headphones, one speaker of the room, or stereo for
  another room. A spare phone can stay a speaker for good
- **Images for Raspberry Pi**: write one to a memory card, and the Pi is a speaker of the room, or the computer that runs
  Audio Ninja
- **ESP32 boards as speakers** (experimental): a small board with an amplifier plays one speaker of the room, or stereo
- **Calibration finds where your speakers stand**, and an Android phone can be its microphone
- **Tap where you sit**, and the sound centres there
- **Two kinds of noise handling**: it plays a little louder while a fan runs, and it takes background noise out of a
  microphone or line input. Both are off until you turn them on
- **3D sound on headphones from measured ears**, a dummy head's or your own, so front, back and above sound different
- **A Stop button**, and radio stations that only give a playlist link play
- **How full a speaker's battery is**, for Android phones and for Bluetooth speakers that report it
- **Bluetooth**: on Linux, each speaker is an output of its own. Linux and Windows 11 also tell LE Audio, the newer kind,
  from the classic one
- **AES67** works with the Linux packages, and RAVENNA equipment finds the stream
- **A security fix for IAMF files**: a damaged or malicious one could make 0.2.0-rc.1 write past the end of its memory.
  Please update, above all if you play files from people you don't know

**Before you start:**

- **It has only played through simulated and virtual sound.** Nobody has reported trying it on real speakers yet. Turn
  your amplifier down before the first sound.
- **The Android app has only run on emulated phones**, whose sound goes nowhere. Nobody has reported trying a real one
  yet, so how well a phone keeps in time as a speaker, or measures as a microphone, isn't known.
- **The Raspberry Pi images have only run on an emulated Pi.** Nobody has reported trying a real one or a sound board yet.
- **The firmware for ESP32 boards has only run on emulated ones**, which have neither Wi-Fi nor sound. Expect surprises.
- **Finding speakers, centring the sound and both kinds of noise handling** were only tested with calculated rooms and
  recordings, not with a real microphone. Nobody has listened to the measured ears yet.
- **Batteries, LE Audio and AES67** were only tested with simulated devices.
- **Nobody has tried the Windows and macOS versions by hand yet.** Installing and using them is tested automatically,
  without sound.
- **Only the Android app is signed.** Windows and macOS warn you when you open the installer, and "Start it" says what
  to do.

**What it does:**

- Plays music files, IAMF 3D audio, internet radio and your music folders on 27 speaker layouts, or one you draw
- Uses wired outputs, other computers, Android phones, ESP32 boards, Snapcast, Sendspin, AES67, Google Cast, DLNA
  and Bluetooth speakers together
- Measures your room with a microphone or an Android phone, finds where the speakers stand and corrects each one
- You control it in a browser, from an Android phone, from the command line, or from Home Assistant

**Get it for your system:**

| System | File |
|---|---|
| Windows 10 or 11, Intel and AMD | `audio-ninja-windows-x86_64-setup.exe` |
| macOS 13.3 or newer, Apple silicon and Intel | `audio-ninja-macos.pkg` |
| Debian 12, Ubuntu 24.04, or newer | `audio-ninja_0.2.0-rc.2-1_amd64.deb`, or `_arm64.deb` for ARM |
| Fedora 44 or newer | `audio-ninja-0.2.0-rc.2-1.x86_64.rpm`, or `.aarch64.rpm` for ARM |
| Arch Linux | `audio-ninja-0.2.0rc.2-1-x86_64.pkg.tar.zst` |
| Other Linux with glibc 2.36 or newer | `audio-ninja-linux-x86_64.tar.gz`, or `-aarch64` for ARM |
| Raspberry Pi 3B, 3B+, 4, 5 or Zero 2 W that does nothing else | `audio-ninja-for-raspberry-pi.img.xz` |
| Android 10 or newer, together with one of these | `audio-ninja-android.apk` |
| The same Raspberry Pis as a speaker, together with one of these | `audio-ninja-speaker-for-raspberry-pi.img.xz` |
| A board with an ESP32-S3 or the first ESP32 as a speaker, together with one of these | `audio-ninja-speaker-esp32s3.bin` or `audio-ninja-speaker-esp32.bin` |

The Raspberry Pi files are added about an hour after the others. If they aren't under **Assets** yet, look again later.

**Start it:**

- **Windows:** open the file. If Windows says it protected your PC, choose **More info**, then **Run anyway**.
- **macOS:** open the file and close the warning. Then choose **Open Anyway** in **System Settings**, under **Privacy &
  Security**.
- **Debian and Ubuntu:** `sudo apt install ./audio-ninja_0.2.0-rc.2-1_amd64.deb`
- **Fedora:** `sudo dnf install ./audio-ninja-0.2.0-rc.2-1.x86_64.rpm`
- **Arch:** `sudo pacman -U ./audio-ninja-0.2.0rc.2-1-x86_64.pkg.tar.zst`, then
  `systemctl --user enable --now audio-ninja-daemon`
- **Other Linux:** unpack the file and run `./audio-ninja-daemon` in that folder in a terminal
- **Raspberry Pi:** write the file to a memory card, which erases the card, and set up the Wi-Fi as in
  [Raspberry Pi image](https://mr-u0b0dy.github.io/audio-ninja/speakers/raspberry-pi/)
- **ESP32 board:** wire it, write the file to it from your browser, and set it up with your phone, as in
  [ESP32 speaker](https://mr-u0b0dy.github.io/audio-ninja/speakers/esp32/)

Then open **Audio Ninja** on Windows or macOS, or `http://localhost:8080` in a browser on the same computer. For a
Raspberry Pi, open `http://audio-ninja.local:8080` on another device in your network. That asks for a code, and its
page says where to find it. Audio Ninja runs in the background and starts at each login, except from an unpacked
file. The [quick start](https://mr-u0b0dy.github.io/audio-ninja/get-started/quick-start/) goes on from there.

**If you have 0.2.0-rc.1:** install the new file over it in the same way. Your setup stays.
[Update](https://mr-u0b0dy.github.io/audio-ninja/get-started/update/) has the steps for each system.

**On an Android phone or tablet:**

1. Install this version on the computer first. The QR code and finding the computer don't work with 0.2.0-rc.1.
2. [Let other devices in](https://mr-u0b0dy.github.io/audio-ninja/get-started/phone-and-other-computers/#let-other-devices-in)
   on the computer. The phone has to be in the same Wi-Fi.
3. If you have a test build of the app, remove it: Android doesn't install this one over it.
4. Open `audio-ninja-android.apk` on the phone and allow your browser to install apps. It isn't on Google Play, so Play
   Protect may say that it doesn't know the app.
5. Press **Scan the code** in the app.

[Android app](https://mr-u0b0dy.github.io/audio-ninja/android/) has the rest. At first the phone is a remote control, and
the music plays on the computer's speakers. To hear it on the phone too, turn that on once on the computer, as in
[Your phone as a speaker](https://mr-u0b0dy.github.io/audio-ninja/speakers/phone-as-speaker/).

For Linux there are two more packages: `audio-ninja-desktop` opens the app in a window of its own, and
`audio-ninja-speaker` turns another computer into a speaker. On Windows and macOS both are in the installer. The other
files for these two have only the programs for a terminal.

Two more experiments aren't in these files, and their pages say how to build them in:
[broadcasting to Auracast speakers and earbuds](https://mr-u0b0dy.github.io/audio-ninja/speakers/auracast/), on Linux only,
and [less of a steady low hum at your seat](https://mr-u0b0dy.github.io/audio-ninja/sound/anti-noise/).

Audio Ninja asks GitHub once a day whether a newer version is out, and tells you. It doesn't install it by itself. You can
turn this off in **Settings**.

`checksums-raspberry-pi.txt` has the SHA-256 of the Raspberry Pi files, and `checksums.txt` of all others.
Raspberry Pi is a trademark of Raspberry Pi Ltd, and ESP32 one of Espressif Systems. Neither has made or endorsed these
files. Please
[say what worked and what didn't](https://github.com/mr-u0b0dy/audio-ninja/issues), and report a security problem
[privately](https://github.com/mr-u0b0dy/audio-ninja/security/advisories/new).

Everything that changed is in the
[changelog](https://github.com/mr-u0b0dy/audio-ninja/blob/v0.2.0-rc.2/CHANGELOG.md).

### Security

- **IAMF files can't write past the end of a buffer any more.** libiamf, the decoder inside Audio Ninja, believed the
  sizes and counts in a file. Now it refuses a file in which they don't fit. 0.2.0-rc.1 has this problem. Checked with
  tens of thousands of damaged files.
- The Android app has a version of Jackson, which reads the messages between its parts, without known security problems.
  Its build tools are up to date too, and the Gradle that builds it is checked by its SHA-256.

### Fixed

- IAMF files with FLAC frames of more than 8 KB play. They could crash the daemon before.
- A live input that starts again for a network speaker is sent early enough. It was about 30 ms ahead before, which was
  too late for most speakers.
- **AES67 works with the service of the Linux packages.** The service ignored the right to open the clock ports that the
  guide has you give the daemon, so the daemon stopped as soon as AES67 was on. 0.2.0-rc.1 has this problem. Tested with
  installed packages and a virtual sound card.
- For people who report problems or work on the code: GitHub shows the forms for a new issue, and the development
  container (`.devcontainer/`) builds.

### Added

- **An Android app**, for Android 10 and newer: the same screens as on the desktop, to install by hand.
  It was tested on an emulated phone only. [Android app](https://mr-u0b0dy.github.io/audio-ninja/android/) says how to
  get it.
- **The release page has the Android app**, `audio-ninja-android.apk`, signed with a key that only the maintainer has. It
  doesn't install over a test build: remove that one first.
- **Connect the Android app by QR code**: Settings, Phones and other computers, shows one with the computer's address and
  code, and the app scans it. It also lists the computers on the Wi-Fi that run Audio Ninja, and keeps their codes
  encrypted. Tested on an emulated phone only.
- **Control the music from the phone's lock screen**: the Android app shows what plays, with its cover, there and in the
  notifications, with pause, next and previous, and the phone's volume keys change the volume of Audio Ninja. Tested on
  an emulated phone only.
- The daemon announces itself on the network (mDNS) once other devices may connect. `--no-mdns` turns it off.
- `GET /api/v1/auth/pairing`: the addresses and the code that another device needs.
- On a phone, Now playing has the daemon on top, as a button that opens the picker.
- **An Android phone as a speaker**, in time with the others: as headphones that hear the whole room, as one speaker of
  it, or in stereo for another room. Choose under **Room → This phone** in the Android app. It plays on with the screen
  off, and its notification has a button to stop. The daemon needs `--speaker-port` and `--timesync-port` for it. Tested
  on emulated phones only.
- `GET /api/v1/info` has `speaker_port`, the port for network speakers.
- **Stays audible over room noise.** With a microphone in the room, everything plays a little louder while a fan or a
  dishwasher runs, by at most 6 dB unless you change it, and goes back slowly after. Or only voices do. What the speakers
  play is taken out of what the microphone hears, so the music doesn't raise itself, and talking or a knock doesn't count.
  Off until you turn it on under **Sound → Room noise**; the microphone is open only while something plays, and no sound is
  kept. Not with Google Cast, DLNA or HTTP streams. Also `audio-ninja room-noise` and `/api/v1/room-noise`. Tested in
  calculated rooms only.
- **Takes background noise out of a microphone or line input.** Under the input, choose Light for steady noise such as a
  fan, or Strong to leave only voices; off until you choose it, and kept for each input. Light adds 20 ms of delay, Strong
  40 ms and about 8 MB to the daemon. Strong takes music out as well. Also `audio-ninja input noise` and
  `/api/v1/input/noise-reduction`. Tested with recordings only, not with a real microphone.
- **Calibration finds where your speakers stand.** Type the distance of one speaker, measure again with the microphone
  50 cm to the right of your seat and 50 cm in front of it, and the app shows how far away and in which direction each
  one is. Your layout changes only when you press **Move the speakers**, and **Put them back** undoes it. It works for
  speakers on one wired output; heights come from your layout. Also `audio-ninja positions` and `/api/v1/placement`.
  Tested in calculated rooms only.
- **Images for the memory card of a Raspberry Pi** (3B, 3B+, 4, 5, Zero 2 W): one makes it a speaker of the room, the other
  runs the daemon with the app. A file on the card or a page on your phone sets up the Wi-Fi, the name and the sound board.
  Without a password for anybody, with SSH off until you add a key, and with a read-only card if you like. Tested on an
  emulated Raspberry Pi only ([guide](docs-site/src/content/docs/speakers/raspberry-pi.md))
- **Calibrate with your phone.** In the Android app, **Calibrate** now listens with the phone itself: press **Start
  measuring**, put the phone at your seat within ten seconds, and leave the app open. Finding where the speakers stand
  works with it too. Delays and levels are as good as with any microphone; phones hear deep bass poorly, so check a
  subwoofer by ear. In a browser it can't work. Tested in calculated rooms and on emulated phones only.
- **Centre the sound on your seat.** Under the plan of your room on **Now playing**, press **Change seat** and tap where
  you sit. Closer speakers wait and play quieter, surrounds move with you, and the music plays on without a click. Save
  places such as your armchair, and go back to them or to the main seat with one press. Your calibration stays as it is;
  headphones and other rooms don't change. It needs the real distances of your speakers in the layout. Also
  `audio-ninja seat` and `/api/v1/seats`. Tested in calculated rooms only.
- **A spare phone as a permanent speaker.** In the Android app, under **Room → This phone**, make an old phone or tablet
  one speaker of the room, or a stereo mix. It starts with the phone, plays with the screen off, and comes back by itself
  after the Wi-Fi, the computer or another app was in the way. Android 15 and newer need a switch in Android's settings
  for that, or a tap after each restart. Hold a button for two seconds to end it. Tested on emulated phones only.
- **See how full a speaker's battery is.** Android phones that play as a speaker, and Bluetooth speakers that report it to
  Linux, Windows or macOS, show their charge in **Room** and **Health**. At 20% the app says to charge soon, on the plan
  of your room too, and at 5% it warns on every screen that the speaker will stop. Other speakers don't report a charge,
  and show none. Also in `audio-ninja sinks list`, `GET /api/v1/sinks` and the `sinks` event. Tested with simulated
  speakers and emulated phones only.
- **RAVENNA equipment finds the AES67 stream.** The daemon now announces the stream over mDNS and serves its description
  over RTSP, on TCP port 8554 (`--aes67-rtsp-port`), beside the announcement over SAP that Dante devices read.
  `audio-ninja aes67` shows the address. Tested with a receiver written for the tests, not with real equipment.
- **LE Audio headphones and speakers.** What Linux (PipeWire 1.6 or newer) or Windows 11 plays to over LE Audio, the newer
  kind of Bluetooth sound, is now recognised and labelled. It counts as 0.1 seconds behind instead of 0.2, unless the
  system reports something else. A pair of earbuds is one output. macOS has no LE Audio. Tested with an emulated device
  on Linux and with lists of devices for Windows, not with real headphones.
- **Broadcast to many Auracast speakers and earbuds at once** (experimental, Linux only). They play the stereo mix of the
  room, without pairing, with a name and, if you want, a code. It needs PipeWire 1.6, a Bluetooth adapter that can
  broadcast, and a daemon that you build with `--features auracast`: the downloads don't have it. In **Settings**,
  `audio-ninja auracast` and `/api/v1/auracast`. Tested with an emulated adapter only, never with a real receiver.
- **Each Bluetooth speaker on Linux is an output of its own** with PipeWire and PulseAudio, recognised and with its name,
  as on Windows and macOS. Before, there was only the output that the system uses. A speaker that was switched off plays
  again by itself when it is back, also if it was off when the daemon started.
- **Firmware that makes an ESP32 board a speaker** (experimental): an ESP32-S3 or a first ESP32 with an amplifier such as
  the MAX98357A, or a DAC such as the PCM5102A. Write it from the browser, and set it up with your phone. It plays one
  speaker of the room or a stereo mix, in PCM or Opus. Tested on emulated boards only, which have neither Wi-Fi nor sound
- **Less of a steady low hum at your seat** (experimental): with a microphone there, the speakers on the computer's own
  outputs play the opposite of a fridge's or a fan's hum while no music plays. It works on notes from 30 to 200 Hz, about a
  head's width around the microphone, and stops by itself when the hum gets louder. It isn't in the downloads: build the
  daemon with `--features anc`. Then it is under **Sound → Hum at your seat**, or `audio-ninja anti-noise`. Tested in
  simulation only
- **3D sound on headphones from measured ears.** Headphones mode, and the headphone mix on phones and other computers, now
  play as the ears of a dummy head hear it, so front, back and above sound different. Load a SOFA file to use your own
  ears, or go back to the simple model: **Sound → Ears for headphones**, or `audio-ninja processing ears`. It also takes
  less of the processor than before. Tested in simulation only
- **Stop**, next to the other buttons of **Now playing**, and in the player at the bottom when the window is wide enough.
  A file goes back to its start
- **Radio stations that only give a playlist link play.** Paste the address of an `.m3u`, `.m3u8` or `.pls` file under
  **Internet radio**, or give it to the API. Audio Ninja plays the first address inside that answers. HLS streams, which
  also end in `.m3u8`, still can't be played, and it now says so

### Changed

- **Network speakers with a slow output get their sound earlier.** Each tells the daemon how much its output needs, up
  to 350 ms. Bluetooth headphones on another computer were always late before.
- A network speaker whose output goes away, such as headphones that are unplugged, opens it again when it is back.
- The daemon takes back the announcement of its AES67 stream also when the system stops it, not only after Ctrl+C.
- **The documentation was compared with the program once more**, page by page. Pages say which version they need, and how to
  give the daemon an option when it runs in the background.

## [0.2.0-rc.1] - 2026-12-31

Open-source software that plays music on the speakers you have as one surround system. This is its first release, and a
test version.

**Before you start:**

- **It has only played through simulated and virtual sound.** Nobody has reported trying it on real speakers yet. Turn
  your amplifier down before the first sound.
- **Nobody has tried the Windows and macOS versions by hand yet.** Installing and using them is tested automatically,
  without sound.
- **Nothing is signed.** Windows and macOS warn you when you open the installer, and "Start it" says what to do.

**What it does:**

- Plays music files, IAMF 3D audio, internet radio and your music folders on 27 speaker layouts, or one you draw
- Uses wired outputs, other computers, Snapcast, Sendspin, AES67, Google Cast, DLNA and Bluetooth speakers together
- Measures your room with a microphone and corrects each speaker
- You control it in a browser, on a phone too, from the command line, or from Home Assistant

**Get it for your system:**

| System | File |
|---|---|
| Windows 10 or 11, Intel and AMD | `audio-ninja-windows-x86_64-setup.exe` |
| macOS 13.3 or newer, Apple silicon and Intel | `audio-ninja-macos.pkg` |
| Debian 12, Ubuntu 24.04, or newer | `audio-ninja_0.2.0-rc.1-1_amd64.deb`, or `_arm64.deb` for ARM |
| Fedora 44 or newer | `audio-ninja-0.2.0-rc.1-1.x86_64.rpm`, or `.aarch64.rpm` for ARM |
| Arch Linux | `audio-ninja-0.2.0rc.1-1-x86_64.pkg.tar.zst` |
| Other Linux with glibc 2.36 or newer | `audio-ninja-linux-x86_64.tar.gz`, or `-aarch64` for ARM |

**Start it:**

- **Windows:** open the file. If Windows says it protected your PC, choose **More info**, then **Run anyway**.
- **macOS:** open the file and close the warning. Then choose **Open Anyway** in **System Settings**, under **Privacy &
  Security**.
- **Debian and Ubuntu:** `sudo apt install ./audio-ninja_0.2.0-rc.1-1_amd64.deb`
- **Fedora:** `sudo dnf install ./audio-ninja-0.2.0-rc.1-1.x86_64.rpm`
- **Arch:** `sudo pacman -U ./audio-ninja-0.2.0rc.1-1-x86_64.pkg.tar.zst`, then
  `systemctl --user enable --now audio-ninja-daemon`
- **Other Linux:** unpack the file and run `./audio-ninja-daemon` in that folder in a terminal

Then open **Audio Ninja** on Windows or macOS, or `http://localhost:8080` in a browser on the same computer. It runs in
the background and starts at each login, except from an unpacked file. The
[quick start](https://mr-u0b0dy.github.io/audio-ninja/get-started/quick-start/) goes on from there.

For Linux there are two more packages: `audio-ninja-desktop` opens the app in a window of its own, and
`audio-ninja-speaker` turns another computer into a speaker. On Windows and macOS both are in the installer. The other
files for these two have only the programs for a terminal.

Audio Ninja asks GitHub once a day whether a newer version is out, and tells you. It doesn't install it by itself. You can
turn this off in **Settings**.

`checksums.txt` has the SHA-256 of every file. Please
[say what worked and what didn't](https://github.com/mr-u0b0dy/audio-ninja/issues), and report a security problem
[privately](https://github.com/mr-u0b0dy/audio-ninja/security/advisories/new).

Everything that changed is in the
[changelog](https://github.com/mr-u0b0dy/audio-ninja/blob/v0.2.0-rc.1/CHANGELOG.md).

### Security
- **Daemon API token (A3)**: remote access is opt-in (`--bind 0.0.0.0`, or `bind` under
  `[api]` in the setup file) and requests from other devices need
  `Authorization: Bearer <token>`, or get `401`. The daemon makes a random token on first
  use and keeps it in `api-token` next to the setup file (owner-only on Unix). Requests
  from the daemon's own computer stay token-free unless `--require-token-for-loopback`
  is set. The live events WebSocket also takes the token as `?access_token=` or a
  `bearer.<token>` `Sec-WebSocket-Protocol` entry. The Origin guard is unchanged.
  Tested in simulation and loopback only.

### Added
- **A notice when a newer version is out**: the daemon asks GitHub once a day, and the app and `audio-ninja updates` say so
  and how to get it on that system. Test versions are told of newer test versions. Nothing is installed by
  itself, and the request says nothing about the user, the setup or the version. It can be turned off in the app, with
  `audio-ninja updates off` or with `--no-update-check`. Tested with made-up releases, because there is no real one yet.
- **Linux packages (roadmap F1)**: `scripts/build-packages.sh` makes `.deb` and `.rpm` packages of the daemon with the
  command line, the desktop window, and the network speaker program. The daemon's service starts for everyone who logs in,
  with their own sound and music, and takes options from `~/.config/audio-ninja/daemon.env`. The speaker's service starts
  with the computer. Removing a package leaves people's setup and music alone and says where they are. Each package is
  installed, used, updated and removed on six fresh Debian, Ubuntu and Fedora systems in CI, with a virtual sound card.
  A release takes its text from this file.
- **Packages for Arch Linux** (roadmap F2): `scripts/build-arch-packages.sh` makes them from the `.deb` packages, with the
  same programs and services. As usual on Arch, people turn the services on themselves. CI installs, uses, updates and
  removes them on a fresh Arch system.
- **Installers for Windows and macOS** (roadmap F3, F4): the app in a window, the daemon, the command line and the network
  speaker program in one. The daemon starts at login without a window, and takes options from `daemon.env`. The Windows one
  needs no administrator; the macOS one is for Apple silicon and Intel. Both are unsigned. CI installs, uses, updates and
  removes them on Windows and macOS.
- **Programs for systems without a package**: one file for each of Linux, macOS and Windows, with the three programs under
  their own names. The ones for Linux are built on Debian 12, so they also run on systems older than the newest Ubuntu.
- **A guide for playing Spotify (roadmap D5)**: on Linux, Spotify's own player for computers, Soloist, plays into an output
  of its own, and Audio Ninja plays that. It needs Spotify Premium and a key from Spotify. Only Audio Ninja's half was
  tried, with virtual outputs and another program: never with Soloist or a Spotify account. It replaces the planned
  receiver, because Spotify is reported to refuse the library it would have used.
- **Get started, rewritten and followed on a fresh computer (roadmap H6)**: installing is one command now, `make install`,
  and the list of what to install has Git, which was missing. The quick start says to pick "Stereo" for two speakers,
  because the app may offer 5.1, and to turn the volume down before the first file. New pages: control Audio Ninja from
  a phone or another computer, set it up from the command line, Home Assistant's one media player, and its entities and
  MQTT topics. The page about the app is a reference for every screen, the Sendspin players in Settings included.
- **Speakers pages checked against the code (roadmap H6)**: every page of the Speakers section is rewritten, one task per
  page, and its commands were run. New pages: what a stereo zone plays, how to measure sync, and the network protocols
  in one place. Corrected: how to get surround from one output on Linux, how older Snapcast clients take the address, that
  channels count from 0 on the command line and from 1 in the app, how to give the daemon the clock ports for AES67, and
  where to put the computer's address in a stream's link.
- **"Sound" pages rewritten (roadmap H6)**: how to make titles equally loud, bring quiet parts up and listen on headphones,
  each with the steps, a check and what to do when it goes wrong. New: everything that happens to the sound, in order.
  The three pages that compared VBAP, HOA and HRTF as features are gone: the player uses pairwise panning, and "Use the
  library" says what else the code has and what is unfinished in it. Known faults are named where they matter.
- **"Your room" pages rewritten (roadmap H6)**: each page now does one thing, with steps for the app first, how to check that
  it worked, and what to do when it didn't. How the bass, the calibration and the layout file work have pages of their own.
  Corrected: how preset names count speakers, what `layout set` does to the wiring, which field of a layout file wins, and
  that the calibration tone ignores the volume.
- **Documentation by task (roadmap H5)**: the docs site has new sections that follow what you want to do (Get started, Listen,
  Your room, Speakers, Sound, Android app, Home Assistant, Reference, Developers), and a page that says "Planned" for
  every feature on the roadmap that isn't built. The homepage says only what works today and what was tested. New
  pages: wired speakers, an overview of each section, the HTTP API with commands that work, and a style guide with
  templates. The list of preset layouts is made from the file the daemon reads. Three pages are gone because they
  described things that don't exist: firmware updates, "Daemon workflow" (options, zones and metrics that the daemon
  never had) and "API usage examples" (calls that it doesn't answer). Old addresses lead to the new pages.
- **Reference pages made from the program (roadmap H6)**: the list of commands, the options of the daemon, and what each
  API endpoint takes and answers come from the code, and a check fails when they differ. The pages now have every
  command, option and endpoint, and say which parts of the terminal screens and the API don't do anything yet.
- **Developers pages rewritten (roadmap H6)**: the release process says what the workflow does for the five systems, where
  the version is written, and what will probably fail the first time. The made-up release schedule, support policy and
  hand-built archives are gone. The UI spec lists what of the design isn't built yet, and the style guide says which
  lists are made by a program.
- **Listen pages rewritten (roadmap H6)**: the pages about files, music folders, radio, phones, music servers, inputs and
  IAMF start with what was tested, give the steps in the app and commands that were run, and say what to do when something
  goes wrong. Sending files, the play queue and the computer's own sound have pages of their own. Corrected: how to
  name an input, which `.m4a` files play from a web address, and what the queue does at an item that can't be played.
- **README and roadmap that match the code (roadmap H1)**: the README says what works today, how each kind of
  speaker was tested, what Audio Ninja doesn't do, and how to build it. Gone are a setup script that doesn't
  exist and an old number of tests. The roadmap page is rewritten in plain words and takes the status of
  each item from the plan; a docs change can't merge while the two differ.
- **The documentation site in the app's look (roadmap H4)**: rebuilt with Astro and Starlight, with the app's
  colours and font, light and dark themes, search that runs in the browser, and a room plan on the homepage.
  Every page is carried over with its text unchanged, and links to the addresses pages had before lead to
  the same page and heading. A pull request that changes the site can't merge with a broken link, a
  Markdown lint error or an accessibility problem.
- **Calibration in noisy rooms (roadmap N3)**: before each speaker, calibration listens to the room for
  2 s, then plays its sweep 3 times (`repeats`, 1–5) and averages them. A sweep that a sudden noise
  spoils is left out. When a speaker doesn't stand 15 dB above the noise at the frequencies the
  corrections use, the run stops there and says why ("Too noisy below 200 Hz. Is a fan or dishwasher
  running?"), and the app offers to measure up to 6 dB louder, never above the existing −3 dBFS limit. The
  Calibrate view has a microphone meter with the room's noise. A speaker that is off now stops the run
  instead of pulling the others' level down. Measuring takes longer: about 90 s for 5.1, or 40 s with
  `--repeats 1`. New in `GET /calibration/status`: `step`, `sweep`, `mic`, `request`, `louder_db`, and
  `bands` and `sweeps_used` per result. Tested in simulation only, not in a real room.
- **The computer's own sound (roadmap D1)**: "Play the computer's sound" in Sources, or
  `audio-ninja transport load-input --device system`, plays whatever the computer plays. On Linux
  (PipeWire or PulseAudio) an output called "Audio Ninja" appears in the sound settings while it plays,
  and what is sent there plays only through Audio Ninja; the "Monitor of …" inputs of other outputs are
  listed now too. On Windows it captures the default output. On macOS it finds a virtual device such
  as BlackHole, or says what to install. Audio Ninja never captures what it plays itself: its own
  streams are kept off its output, and elsewhere it refuses to play on the output it captures. New
  `GET /api/v1/input/system` and `audio-ninja input system`. Why a live input ended now shows as the
  player's last problem in Health, and the daemon ends cleanly on Ctrl+C and on a request from the system.
  Tested on Linux in simulation and with virtual outputs only; never run on Windows or macOS.
- **Licence audit (roadmap A6)**: CI checks that every crate and npm package has a licence that fits an
  Apache-2.0 program (`make licences`, `deny.toml`), and release archives now carry `LICENSE`, `NOTICE` and
  `THIRD-PARTY-LICENSES.txt` with every licence text. `NOTICE` gained the app's font, the loudness meter's
  filter (its formulas and constants are libebur128's, MIT, which wasn't credited before) and the test
  data. New "Legal" page. The plans to decode Dolby formats are gone from the docs, the four `-height`
  layouts are now called "9.1 with heights" and so on (their ids stay), and the core library's
  `SpeakerLayout::atmos_7_1_4()` is `immersive_7_1_4()`; the old name works for one more release.
- **Sendspin pairing (roadmap C6)**: Audio Ninja can pair with Sendspin servers such as Music Assistant,
  and with the Sendspin players it plays on, so that each side knows it talks to the right one. As a
  player it shows a six-digit code to type into the server, or gives a token; the new **Only paired
  servers can play** keeps every other server out. Players that insist on pairing can now be used:
  type the code they show or speak or that is printed on them, or their token. In the app's Settings,
  in `audio-ninja receivers pair|only-paired|forget` and `audio-ninja sendspin list|pair|unpair`, and
  in the API (`/receivers/{id}/pairing`, `/sendspin/players`). Without pairing everything works as
  before. New optional `unpaired_access` under `[receivers.sendspin]` (older files load unchanged).
  Follows the Sendspin specification at `ab78a8f`. Tested in loopback only, also with aiosendspin
  14.0.2, the library Music Assistant uses; not with the Music Assistant app or real speakers.
- **Home Assistant (roadmap E1)**: Audio Ninja shows up in Home Assistant as a device, through an MQTT
  broker: play, pause and stop buttons, volume, source, title, artist and cover, a switch for each
  receiver, and sensors for the playback state, the sync error and underruns. The guide has the
  few lines that combine them into one media player, which Home Assistant's MQTT discovery doesn't have. Off until a broker is set with `audio-ninja
  mqtt connect HOST[:PORT] --username NAME` or `POST /api/v1/mqtt`. **Anyone who can publish on the broker can
  control playback**, and MQTT over TLS is not built yet. The password is kept in `mqtt-password` next to the
  setup file, owner-only on Unix, and is never logged or shown. New optional `[mqtt]` setup section (older
  files load unchanged), `GET|POST /api/v1/mqtt` and `audio-ninja mqtt` commands. Tested with Home Assistant
  2026.12.3 and Mosquitto on one computer with simulated sound; not with real speakers.
- **The app is tested in a browser (roadmap J10)**: every pull request that changes the app, the daemon
  or the core runs the built app in Chromium against a real daemon with a null output: first setup,
  playing, volume, editing a layout, calibrating with a simulated microphone and pairing a second
  device, plus accessibility checks of every screen in both themes and pictures at three widths
  (`make ui-e2e`). What it found is fixed: speakers on the room plan, rows of the phone's speaker list
  and "Play all" now have the text you see in their accessible names, so voice control finds them, and
  words in the Health table no longer break in the middle on tablets.
- **Track names and covers (roadmap I2)**: Now playing and the player bar show the title, artist and
  cover, and the TUI the title, artist and album. They come from a file's tags, a station's titles,
  a DLNA app, an AirPlay sender or a Sendspin server such as Music Assistant. New
  `GET /api/v1/now-playing`, `GET /api/v1/now-playing/artwork` (behind the API token) and the
  `now_playing` live event. Covers are untrusted: only JPEG, PNG and WebP pictures up to 8 MiB and
  5000 pixels a side are kept, by their contents, and a DLNA app can only have one fetched from its own
  device, the server the music comes from or the internet. Snapcast and internet radio give no
  covers. Tested in simulation and loopback only.
- **IAMF playback checked against AOM's test files (roadmap B4)**: of the 315 official streams a
  player should play, 298 match every speaker reference they have (524 recordings, mono to 22.2),
  11 play but only have headphone references, and 6 with AAC audio are refused. The comparison
  runs in its own CI job when the IAMF code changes. The IAMF page moved to `processing/iamf.md`
  and says what was and wasn't compared. Not yet heard on real speakers.
- **Play from Music Assistant and Snapcast servers (roadmap D6)**: Audio Ninja can be a player
  of a music server and render its music to your whole layout. `audio-ninja receivers enable
  sendspin` makes it a Sendspin player that servers such as Music Assistant find over mDNS (TCP
  port 8928); `audio-ninja receivers enable snapcast [--server HOST[:PORT]]` makes it a client of
  a Snapcast server, the first one found on the network if none is given. PCM, FLAC and Opus, played
  at the time the server asks for, with volume and mute both ways, and titles from Sendspin. Off by
  default. Unless Sendspin is limited to paired servers (C6), any device on the local network can play to it
  while it is on. New optional `server` and `last_server` under `[receivers.<id>]` in the setup file
  (older files load unchanged), and `server` and `connected_to` in `/api/v1/receivers`. Tested in
  loopback, bit for bit, and with the stock snapserver 0.27.0 on one computer; not with Music
  Assistant or real speakers.
- **Google Cast speakers and groups (roadmap C2)**: Cast speakers, displays, TVs and speaker groups
  found by mDNS are stereo-zone sinks `cast:<id>`. In a zone, the daemon starts Google's Default Media
  Receiver on the device and has it play its own HTTP stream (WAV, or FLAC if chosen), reconnects
  when the connection drops, follows a group to another speaker, and stops it when the zone closes.
  When someone casts something else there, or stops it from their phone, Audio Ninja leaves the device
  alone until it is asked back. Expect seconds of delay behind the room: the default of 3000 ms is a
  guess, tuned per device. New `GET /api/v1/cast`, `POST /api/v1/cast/search`,
  `GET|POST /api/v1/cast/{id}`, `POST /api/v1/cast/{id}/start`, `GET|POST /api/v1/cast/{id}/volume`,
  `--no-cast-search`, `audio-ninja cast` commands, a `[[cast]]` setup section (older files load
  unchanged), and the devices in the Room and Health views. Needs the daemon to be reachable from the
  network (`--bind 0.0.0.0`). Tested against a simulated device only.
- **The app in a browser (roadmap J9)**: the daemon serves the app at its own address, such as
  `http://localhost:8080`, or `http://192.168.1.20:8080` from a phone once remote access is on. It is
  the same app as on the desktop and asks for the same code. The page itself holds no token, and the
  API behind it is as closed as before; the daemon accepts its own page only at an IP address or a
  local name, so a public site can't pass for it. Space plays and pauses. Building the daemon with the
  app needs Node.js 22.12 or newer (`make run-daemon`, `make release` and `make install` do it);
  without it the daemon works, and its page says how to add the app. Tested in simulation only.
- **Sound and Calibrate views (roadmap J7)**: the app sets how everything sounds and measures the
  room. **Sound** has a listening mode (Music, Movie, Night, Clear dialogue) and the steps behind it:
  the mix of an IAMF file, compression and loudness, how stereo spreads, headroom, headphones, and
  what the room correction does, with the live peak. **Calibrate** goes from the microphone to the
  result: which speaker plays now, each one's delay, level, EQ and response before and after, then
  apply it or export it for CamillaDSP. With automatic wiring it keeps every speaker on the channel
  it plays on. The live loudness, the microphone's level and the noise floor are not shown, because
  the daemon doesn't measure them yet. Tested with a simulated microphone and outputs only.
- **Bluetooth speakers (roadmap C3)**: a Bluetooth output is now labelled as one and plays a stereo
  mix of the whole layout (a stereo zone), about 0.2 s behind the room. It can be one speaker of the
  layout instead, if you agree to the cost: everything else then plays about 200 ms later to stay in
  time with it, and its sync can wander. macOS and Windows say which outputs are Bluetooth; on Linux
  only BlueALSA outputs are recognised, others can be marked by hand. Any output with two channels
  can be made a stereo zone. New: `POST /sinks/use`, `local` and `added_delay_ms` in `GET /sinks`,
  `audio-ninja sinks use`, `[[outputs]]` in the setup file, and the choice and its warning in the Room
  view. **If you had speakers wired to a Bluetooth output, wire them again**: that wiring is left out,
  with a warning, until the output is used as one speaker. Tested with simulated outputs only.
- **Health, Settings and the first setup (roadmap J8)**: the app's Health view says in one line
  whether anything needs attention, then shows latency, sync error, dropouts and status for each
  output, with the way to fix it, and saves a diagnostics report without codes or file names. What
  isn't measured shows "—": network speakers don't report their sync, and the daemon measures its CPU
  use only on Linux. Settings has the code for other devices and a button for a new one, the default
  output, receivers on and off, the music folders and what becomes of files sent from other devices.
  The first setup opens by itself while the daemon has no speakers: connect, pick an output and a
  layout that fits it, hear a tone on each speaker, play something. `GET /api/v1/sinks/active` gives the
  open outputs with their counters without looking for devices. Tested with simulated outputs only.
- **Bass management (roadmap L4)**: make a speaker *small* and its bass below a crossover (80 Hz, or 40
  to 250) goes to the subwoofers, with a 4th-order Linkwitz-Riley crossover that sums flat. Up to four
  subwoofers share the bass, each with its own level and delay from its wiring, which calibration
  fills in. In the layout editor under **Bass**, as `audio-ninja bass show|set`, and at `/api/v1/bass`;
  the setup file has an optional `[bass]` section. Settings go by speaker id and change without a click
  while audio plays. Headphones, stereo mixes and stereo zones keep the whole sound; a network speaker
  with `--mode channel:LFE` is a subwoofer like any other. Every speaker starts as large. New
  guide: "Bass management". Tested with simulated outputs only.
- **Sources view (roadmap J5)**: the app can choose what plays. Browse the music library and
  play or queue a track or a whole folder; send files from a phone, a browser or another computer,
  with their progress; keep a list of internet radio stations (on the device) and play them; play
  an input of the daemon's computer; turn the receivers for phones and apps on and off; and see,
  reorder and clear the queue, by dragging or with the arrow keys. In the desktop app on the
  daemon's computer, files play from where they are. What a build doesn't have (Spotify, AirPlay,
  Snapcast and Sendspin input, capturing everything a computer plays) is listed as such. The file
  dialog now shows IAMF files too. Tested with simulated outputs only.
- **IAMF rendered for your speakers (roadmap B3)**: an IAMF file's beds, objects and ambisonics
  are rendered for the layout you have set, by the reference decoder: exactly for a standard
  layout, and through the nearest one, then by position, for any other room. Switching the
  layout while it plays renders it anew from the same place. A file with several mixes plays
  the one that fits best; `mix_presentation_id` in `POST /transport/load-file` and
  `transport load-file --mix` choose another. Loudness normalisation uses the loudness the
  file states, so the gain is right from the start. On headphones a mix made for them plays as
  it is. The load response and the playback status have a new `iamf` field. Tested in
  simulation only.
- **Room view and layout editor (roadmap J6)**: the app's Room view has a row for every speaker
  with its output, trim, delay and live level. Press the output to change them, or the codec sent to
  a Snapcast client or network speaker; test one speaker at a time; turn stereo zones on and off and
  see how far behind they are. Headphone listeners have a list of their own. **Edit layout** opens
  the editor: drag speakers to where they stand or type angle, height and distance, give them names
  and standard BS.2051 positions, start from any preset, and save, use, import, export or delete
  layouts. It works from the keyboard and in a phone-sized window. Tested with simulated outputs
  only.
- **Music library and uploads (roadmap D7)**: add folders of the daemon's computer, browse them
  from any client with title, artist, album, length and channel layout, and queue a track or a
  whole folder. Send the daemon a file from another device and play it. `/api/v1/library`,
  `audio-ninja library list|queue|upload|delete|folders|add|remove|uploads|rescan`, and an
  optional `[library]` section in the setup file (older files load without it). The library's
  folders are only read, and paths cannot lead out of them. Uploads need the API token from
  other devices, are at most 500 MB each, must open as audio, and go to a folder of their own,
  where they are deleted after 30 days or, oldest first, past 5 GB, unless they are in the queue;
  all of that can be changed. Queue items can name a library track (`library`). No screen in the
  app yet (J5, J8). See the new guide "Music library and uploads". Tested in simulation only.
- **Now playing with the room plan (roadmap J4)**: the app's home view shows your speakers
  from above, each lit by its real level, with height speakers on a ring of their own, subs and
  stereo zones. Next to it: title and artist, the phone or app that sends the music, a line such as
  "Stereo → your 7.1.4 room", previous and next, a position slider you can drag, the volume and
  the next items of the queue. The arrow keys move between speakers and screen readers hear each
  one's name and whether it plays; with reduced motion the glow stands still. Tested with
  simulated outputs only.
- **Preset layout library (roadmap L2)**: 27 ready-made layouts, up from 9, in four groups:
  small rooms (mono to 3.1.2 and quad), home theatre extras (5.1.4 with wides, 7.2.4, 9.1.4,
  9.2.6, and 9.1 to 13.1 with heights), the IAMF layouts, and ITU-R
  BS.2051 sound systems A to J up to 22.2. They are data (`crates/core/presets/layouts.toml`),
  and a test checks every angle against the BS.2051-3 tables, as read from the EBU's and AOM's
  reference renderers. `GET /api/v1/layouts/presets`
  and `audio-ninja layout presets` list them, by group. The standard's names (`4+5+0`) work as well. See the new guide "Preset speaker layouts".
- **Headphone and stereo mixes for network speakers (roadmap C11)**: `audio-ninja-speaker
  --mode binaural` plays the whole layout on headphones, `--mode stereo_zone` a stereo mix of
  it, and `--mode channel:SL` one speaker's channel, all in time with the room and without
  wiring. `--facing` turns a mix for somebody who does not face the front. Listeners join and
  leave while the room plays on, and a mix is made only while somebody asks for it. `GET
  /api/v1/sinks`, the `sinks` event and `audio-ninja sinks list` show them apart from the
  room's outputs. The protocol stays at version 1: speakers from before this keep playing the
  channel they are wired to. Tested in simulation and loopback only.
- **App shell (roadmap J3)**: the app has its navigation (a rail, icons only in a narrow
  window, tabs at phone width), a mini player with play, progress and volume on every view, Light,
  Dark and System themes, and a status dot that opens the daemon picker. **Settings → Add a
  daemon** connects to a daemon on another computer with its address and token, tried before the
  app switches to it. For that, the desktop app's security policy now allows HTTP and WebSocket
  connections to any host; everything else still loads only from the app itself. Now playing has
  the basic controls; the other screens say they aren't ready until J4 to J8 build them. The
  window can now be made as narrow as a phone. Tested on Linux, with a second daemon on the same
  computer.
- **Saved speaker layouts (roadmap L5)**: keep up to 100 named layouts, switch between them
  while audio plays, and share them as files. `/api/v1/layouts` lists, adds (a copy of a
  preset, your own speakers, or the layout in use), changes, deletes, activates, exports
  and imports them; `audio-ninja layout list|save|new|use|rename|delete|export|import` does
  the same. A switch keeps the wiring of
  speakers whose ids match, brings back what each layout had before, and lists the speakers
  left to wire. While playing it is a 20 ms fade out and in instead of a click; when the
  outputs change, the old ones play out first. Files are versioned JSON without the wiring.
  Kept in the setup file (`active_layout`, `[[saved_layouts]]`; older files load with none).
  The `speakers` event gains `active_layout`, and layout requests take a speaker `latency`.
  Tested with simulated outputs only.
- **Typed API client and live state for the app (roadmap J2)**: `crates/gui/ui/src/api/`
  has TypeScript types generated from `crates/daemon/openapi.yaml` (CI fails when they are
  stale; `make ui-types` updates them), a small client with token support and clear errors,
  and one store that follows the daemon's live events: it reconnects with back-off, stops at
  a refused token, and takes meters only while something shows them. The app's starting page
  now says whether it is connected to the daemon. `openapi.yaml` describes what each live
  event carries, and which fields are always there.
- **Play from your phone (roadmap D3)**: music apps on the local network can find Audio Ninja
  as a DLNA/UPnP renderer and play to it, with pause, seek, volume and mute, and events that
  keep the app in step. Off by default: `audio-ninja receivers enable dlna`, or
  `POST /api/v1/receivers/dlna`. It listens on its own port (49210) that never serves the
  API, answers the local network only, and refuses URLs that lead back into the computer.
  The last sender wins, or `keep_playing` refuses senders while something plays. New
  `/api/v1/receivers`, `receivers` event topic and `[receivers]` in the setup file (additive;
  older files load with receivers off). AirPlay, Spotify Connect and Snapcast input will
  build on the same framework. Tested in simulation and loopback only
- **AirPlay 1 receiver (roadmap D4)**: `audio-ninja receivers enable airplay` makes Audio Ninja
  an AirPlay 1 (RAOP) speaker, found over mDNS. It plays Apple Lossless and PCM at the time the
  sender asks for, asks for lost packets again, and follows the sender's pause, volume, mute and
  titles. Off by default; TCP port 49220 and UDP ports 49220 to 49222, for the local network
  only. **Unencrypted senders only**: Audio Ninja has no Apple key, so iPhones, iPads and Macs
  may see it and refuse to play, and AirPlay 2-only senders don't see it. `warning` on the
  receiver says when a sender gave up for that reason. Tested with a simulated sender, and with
  PulseAudio and PipeWire on a virtual network; not with any Apple device.
- **Opus and FLAC for network speakers (roadmap C4)**: `audio-ninja sinks codec <sink>
  opus` (or `POST /api/v1/sinks/codec`) sends one channel to an `audio-ninja-speaker` or a
  Snapcast client as Opus, about 120 kbit/s instead of 820; Snapcast clients can also get
  lossless FLAC. The default stays PCM. The choice is per speaker, saved in the setup file
  (`[[codecs]]`; older files load as PCM), and changes over while playing. Opus and PCM
  speakers play in step, lost Opus packets are concealed, and speakers from before this
  release keep getting PCM. `GET /api/v1/sinks` shows each speaker's `codec`. Tested in
  simulation and with the stock snapclient 0.27.0 on one machine only.
- **Internet radio, more formats and a play queue (roadmap D2)**: MP3, AAC-LC (`.m4a`,
  ADTS `.aac`), Ogg Vorbis, Opus (mono to 7.1) and ALAC now play, from files and streams,
  with pure-Rust decoders only (symphonia's AAC-LC, not fdk-aac; Opus via `opus-pure`).
  `POST /api/v1/transport/load-url` plays HTTP(S) and Icecast streams: playback waits for
  a buffer (`buffer_ms`, default 2 s, again after running dry), a dropped connection is
  retried with back-off, and the station name and ICY title show in playback status and the
  `transport` event. `/api/v1/queue` adds, removes, moves and plays files and URLs, moves on
  to the next item at the end of a track, is kept in the setup file (`[queue]`; older files
  load with an empty queue) and has its own `queue` event. HE-AAC (AAC+) and playlist files
  are not supported yet. Tested against a local test server only.
- **Any mix on any speakers (roadmap L3)**: content is placed by position instead of by channel
  number. Each channel plays on the speaker with its position; without one, it is panned between
  the two around it (or, behind a stereo pair, goes to the nearer one), and height channels
  without height speakers play at ear level in the same direction. Every channel keeps its
  energy. What the channels are comes from the file (WAV mask, FLAC, Vorbis, Opus, ALAC, IAMF),
  or from their number up to 7.1.4 and 22.2, and shows as `channel_labels` when it is loaded.
  New `spread` setting (`POST /processing`, `processing set --spread fill`) plays stereo and mono
  on every speaker instead of the front ones. Tested in simulation only.
- **App UI scaffold (roadmap J1)**: the new React + Vite + TypeScript frontend in
  `crates/gui/ui/`, with the Daylight design tokens (light and dark themes, following the
  system unless one is chosen), Schibsted Grotesk bundled under the SIL OFL, and tests that
  check the tokens against the UI spec and every colour pair's contrast. `make ui` builds it,
  `make run-gui-dev` runs it with live reload, and CI builds and tests it on Linux, macOS
  and Windows. Needs Node.js 22.12 or newer.
- **Layout model v2 (roadmap L1)**: every layout speaker has a stable `id` you choose, a `name`,
  an optional ITU-R BS.2051 `label` (`M+030`, `U-045`, `T+000`, `LFE1`…), a `kind`
  (`full_range` or `subwoofer`) and a position as `azimuth`/`elevation`/`distance`; layouts
  hold 1 to 64 speakers and record the preset they are `based_on`. `POST /api/v1/layout`
  takes custom layouts in this shape (the old `preset` and `speaker_id` requests still
  work), refuses invalid ones with a message, and answers with the new layout. Routes are
  keyed by speaker id, so renaming or moving a speaker keeps its routes. `GET /layout`
  keeps the old `role` and Cartesian `position` fields for older clients. Setup file
  version 3: older layouts are converted on loading, keeping speaker ids and routes.
  Stereo zones fold speakers by label or position instead of by id. Tested in simulation
  only
- **CI**: Windows (`windows-latest`) runs clippy, dev and release builds and the full nextest suite on every PR, alongside Linux and macOS. Branch rules and required checks documented in `CONTRIBUTING.md`
- **IAMF decoder library (roadmap B1)**: AOM libiamf v2.0.1 vendored with its oar renderer,
  Opus 1.4 and libFLAC 1.4.3, built from source by `cargo build` on Linux, macOS and Windows
  (needs CMake 3.16+ and a C compiler). New crates `audio-ninja-iamf-sys` (raw bindings) and
  `audio-ninja-iamf` (safe streaming decoder: Opus, FLAC and LPCM to any libiamf layout).
  AAC-LC is not built (fdk-aac licence) and libiamf's binaural renderer is left out.
  Not yet wired into playback (B2). Third-party notices in the new `NOTICE` file.
- **IAMF file playback (roadmap B2)**: `POST /transport/load-file` (and `audio-ninja
  transport load-file`) plays IAMF files: standalone `.iamf` streams and MP4 files with an
  IAMF track (plain or fragmented), with Opus, FLAC or LPCM audio. The format is
  recognised from the contents. Length and position are exact (trimmed samples
  counted) and seek is sample-accurate. The stream is decoded to its own largest
  speaker layout (7.1.4 for ambisonics and objects); fitting it to your layout is B3.
  AAC-LC streams are refused. Core cargo feature `iamf`, on by default. Tested on the
  null output with AOM conformance vectors only
- **Daemon**: `POST /api/v1/auth/token/rotate` makes a new API token and retires the old one
- **Daemon**: `[api]` section in the setup file (`bind`, `port`, `require_token_for_loopback`);
  setup file version 2, version 1 files load unchanged
- **CLI**: `--token` / `AUDIO_NINJA_TOKEN`, `audio-ninja token show` and `token rotate`;
  the TUI sends the token too
- **Daemon**: live events over a WebSocket at `GET /api/v1/events`: transport, position (up to 4 Hz),
  meters (1–20 Hz, opt-in), sinks, speakers, calibration and config, each with a daemon-wide `seq`.
  Clients pick topics with `?topics=` or a subscribe message and get each topic's current state first
- **TUI**: live transport and calibration from the event stream (footer shows `live`/`polling`); polls
  every 2 s while the stream is down
- **HTTP audio streams (roadmap A5)**: the stereo-zone sink `http:<name>` serves the whole
  layout folded into stereo at `/stream/http:<name>.wav|.l16|.flac` (16-bit WAV, raw
  `audio/L16`, FLAC) for players that pull a URL; DLNA and Cast outputs will reuse it.
  Stream tokens in the URL (renderer tokens bound to one address), silence while idle,
  reconnects, and the player's buffering reported as latency (`latency_ms`,
  `device_latency_ms`). New `--http-stream`, `GET/POST /api/v1/streams`,
  `DELETE /api/v1/streams/{name}`. Tested in simulation / loopback only.
- **DLNA/UPnP renderers, Sonos included (roadmap C1)**: renderers found by SSDP are
  stereo-zone sinks `dlna:<udn>`. In a zone, the daemon points the renderer at its own HTTP
  stream (FLAC, WAV or L16, from what it lists) with `SetAVTransportURI`/`Play`, restarts it if
  it drops the stream, and sends `Stop` when the zone closes. Per-renderer buffering (the delay
  behind other outputs, default 2000 ms) and format, and volume through RenderingControl.
  New `GET /api/v1/dlna`, `POST /api/v1/dlna/search`, `GET|POST /api/v1/dlna/{udn}`,
  `GET|POST /api/v1/dlna/{udn}/volume`, `--no-dlna-search`, `audio-ninja dlna` commands, a
  `[[dlna]]` setup section (older files load unchanged), and `warnings` in the zones answer
  when a renderer cannot reach a daemon that listens on loopback only. The app and the CLI label zone
  sinks "Stereo zone". Tested against a simulated renderer only.
- **Stereo zones**: `GET/POST /api/v1/zones`; sinks with `capabilities.stereo_zone` play a
  downmix of the whole layout next to the routed speakers. Streams and zones are saved in
  the setup (older setup files load unchanged).
- **Daemon**: `POST /api/v1/transport/seek` endpoint for sample-accurate seeking
- **Daemon**: Real CPU/memory monitoring from `/proc/self` on Linux
- **Daemon**: Per-speaker sync status classification (locked/drift/unlocked)

### Changed
- **MP3, Ogg Vorbis and Opus files play without the short silence** that encoders add at the start and the end.
- **Secure connections, to internet radio for example, no longer use the system's OpenSSL.** They still trust the
  certificates that your system trusts.
- **Building from source needs Rust 1.97** or newer.
- **The app's ID is `io.github.mr-u0b0dy.audioninja`** instead of `com.audio-ninja.app`. The desktop window takes its
  settings along the first time it starts.
- **The daemon's systemd service belongs to a person** instead of the whole system, and moved from `crates/daemon/` to
  `packaging/linux/daemon/`. A service that you set up by hand keeps running. The docs say how to move.
- **The LFE channel plays 10 dB louder when a layout is set (roadmap L4)**, as films are mixed for. If
  you had turned your subwoofer up to make up for it, turn it down again. **If an AV receiver plays
  your speakers over HDMI, it adds the 10 dB itself: run `audio-ninja bass set --lfe-gain 0`.** A
  limiter for the subwoofers alone keeps loud bass below full scale. Without a layout nothing changes.
- **Rooms without a subwoofer play the LFE** on the large speakers at front left and right, at the
  same +10 dB together. It was left out before. Mark small fronts as small to keep it from them:
  `audio-ninja bass set --small FL,FR`.
- **Several subwoofers share a single LFE channel by level, not by energy**: two play 3 dB and four 6 dB
  lower each than before (and then 10 dB louder, as above), so together they are as loud as one.
- **`GET /api/v1/events`: the `config` event** has a `bass` field.
- **Loudness and headphones go by channel position (roadmap B3)**: loudness measurement counts
  the back channels of 7.1 as ITU-R BS.1770-4 has them, 1.5 dB lower than before, and leaves the
  LFE of 5.1.4 and 7.1.4 out. On headphones the channels of those layouts no longer play from
  the front centre.
- **Fold-downs keep each channel's energy (roadmap L3)**: on a stereo output, surrounds are no
  longer 3 dB down and a mono file plays 3 dB lower on each of the two speakers (it used to play
  at full level on both). In a room with a centre speaker, mono plays there. Sides and backs of a
  7.1 file are no longer swapped on a routed 7.1 layout. The library's `downmix_channels`,
  `upmix_channels` and `fit_channels` are gone; use `spatial::PositionMap`.
- **Preset height speakers sit where BS.2051 has them (roadmap L2)**: 30° up instead of 45° in
  `5.1.2`, `7.1.4` and `9.1.6`, and above the fronts (±30° instead of ±45°) in `5.1.2`. Names,
  speaker ids and wiring are the same, and a layout already in your setup keeps its angles until
  you set the preset again. The library's `mapping::PRESET_NAMES` is now `presets::preset_names()`.
- **CI**: pull requests run only what they need: Lint on Linux and Test on Linux, macOS and Windows,
  nothing for docs-only changes, and one required check, `CI passed`. Release builds and coverage run nightly
- `audio-ninja speaker discover` and the TUI's Speakers screen say that network speakers join
  by themselves (`audio-ninja sinks list` shows them); they used to claim a search that never ran

### Deprecated
- `POST /api/v1/speakers/discover`: it never searched for anything. It still answers 202

### Removed
- **The separate browser page (`crates/gui/public/`)** and its design docs: there is one app, on the desktop
  and in the browser. Not carried over: a Stop button (Pause stays), the keys 1 to 5, Esc and
  Ctrl+O, the estimated network traffic, and the file/live/mixed switch, which changed nothing you
  could hear. Also removed: commands of the desktop shell that nothing called.
- **Legacy scaffolding in the `audio-ninja` crate (roadmap A2)**: modules `ble`, `control`,
  `fec`, `ffmpeg`, `iamf`, `jitter`, `network`, `pipeline`, `sync` and `transport`, and the
  speaker buffers and compensator in `latency`. Nothing in the engine used them. For IAMF
  decoding use `audio-ninja-iamf`; for network speakers `speaker_proto` and `sink`; for clocks
  `clock`, `timesync` and `ptp`
- `bincode` and `uuid` dependencies of the `audio-ninja` crate
- Docs page "Codec Integration" (a guide to filling in the removed stubs)

### Fixed
- **Spotify in Sources names its guide (roadmap D5)**: it said "Spotify isn't in this build", as if another build had it. The
  page about the computer's sound now warns that a program can get much louder when the "Audio Ninja" output goes.
- **Choosing an output says when it didn't work**: `audio-ninja output select` said "selected" during a calibration, and for
  an output that can't be opened, although nothing had changed. It gives the reason now.
- **Two inputs or outputs with the same name can be told apart**: the second is listed as "USB Mic #2", in the app too.
  Choosing it used to open the first one. Tried with virtual devices only.
- **Loudness of quad, 7.1 and larger files whose channels have no names**: rear speakers counted 1.5 dB too much. Now
  only those at 60° to 120° do, as in ITU-R BS.1770-5, and the LFE of 7.1.4 doesn't count. `audio-ninja loudness` can
  show up to 1.5 dB less than before for such files.
- **Library only, the player doesn't use them**: `vbap::Vbap3D` was silent in stereo and above a 5.1 room, and could
  pick speakers far from the sound. Every direction plays now, from the speakers around it. `hoa::HoaDecoder` placed
  second and third order wrongly, and the ready-made layouts had left and right swapped. **If you swapped the sides
  yourself to make up for it, take that out.**
- **Very loud deep bass was distorted by the limiter**: it let go within 2 ms, so its gain went up and down with every
  wave of a low note. It now takes about a tenth of a second (100 ms time constant). A 50 Hz tone at full level has
  0.3 % distortion instead of 3.5 %, calculated from the output; nobody has listened to it on speakers yet.
- **Five faults in the sound**, all tested in simulation only:
  - One very loud channel made the quiet ones flutter: the limiter now works on each speaker by itself.
  - Loud surround recordings could distort on stereo zones (Cast, DLNA, Bluetooth): their mix has a limiter now.
  - 6.1 came from straight ahead in Headphones mode: every channel now has its place, and the surrounds count as such
    when the loudness is measured.
  - The attack times of the compression presets did nothing. Speech now reacts in 5 ms, Music in 10 and Cinema in 20,
    and turning compression on or picking another preset no longer starts with a jump.
  - The test tone of a subwoofer is 50 Hz instead of 1 kHz, which a subwoofer hardly plays.
- **A volume change could make the music jump by up to 13 dB**: with "Same loudness for every title" on, any change of
  the volume or in the Sound view started the loudness gain again at 0 dB, so a loud title played much too loud for
  about two seconds. The gain now stays, and glides when you pick another target. The compressor and the limiter go on
  from where they are too, and so does the gain when the output's sample rate changes. Tested in simulation only.
- **Nothing disturbs a calibration any more**, tested in simulation only:
  - Choosing another layout while it measured was accepted, and the measurement then failed with "barely above the noise".
    The layout, the wiring, the stereo zones and the output now stay as they are until it is done or cancelled.
  - Stereo zones (Cast, DLNA, Bluetooth, web address) played its sounds too, a moment after the speaker that was
    measured. They are silent now while it runs.
- **5.1 and 7.1 on Linux**: the centre and the left surround no longer change places, nor the subwoofer and the right
  surround. Audio Ninja asks ALSA and the sound server which speaker each channel is for, and the first setup and the
  automatic wiring go by that. The automatic wiring also uses all speakers of an output now, where it played only the
  front pair until each speaker was wired by hand. Wiring that is saved stays as it is: channels you swapped by hand
  still play on the same speakers. If an earlier first setup left the centre on a surround speaker, change the channels
  in Room, or go back to the automatic wiring with `audio-ninja routing auto`. `GET /sinks` has `speaker_channels` and
  `channel_order` for each output of the computer. Tested with virtual PulseAudio outputs only.
- **The first setup offered 5.1 on a stereo computer**: on Linux it now goes by the number of speakers the sound server
  or the sound card reports, not by the channels an output accepts, and suggests stereo if nothing tells. The other
  layouts are still in the list. Tested with virtual PulseAudio outputs only.
- **A new setup starts at −20 dB**, not at full volume. A saved setup keeps its volume, also one from a version that
  didn't save any.
- **The queue skips what it can't load**: a file that was moved or deleted, or an address that doesn't answer, used to stop
  the music. It now goes on with the next item that can be played, and so does the next button.
- **`transport load-file` takes a relative path**: `audio-ninja` sends the full path, because the daemon usually runs in
  another folder. When the daemon itself gets a relative path that isn't there, the error says that it isn't a full path.
- **The lists of inputs and outputs are right**, tried with virtual devices only:
  - Every input can be chosen by the `id` that `audio-ninja input list` shows, or by its name. No command took those ids.
  - Names are whole. They were cut at the first bracket, so inputs like "Monitor of Desk (USB)" looked like
    "Monitor of Desk", which nothing could find.
  - `max_channels` and `is_default` come from the device. Before, every device had 2 channels and the first output was
    always the default.
  - `audio-ninja output select` works before the list of outputs was asked for.
- **Exporting a calibration before applying it** works for every automatic wiring; the button was off for 7.1.
- **The first play on a newly opened output could be a second or two off** until it was stopped and started again, when
  the output needed that long to wake up. The music now waits for the output, for 3 seconds at most, so the first play can
  start that much later. Tested with virtual PulseAudio outputs only.
- **Calibrating a 7.1 room could swap the side and rear speakers**: with automatic wiring,
  `audio-ninja calibration apply` and `export` (and `POST /calibration/apply`,
  `GET /calibration/export`) put the speakers on the output's channels in the order of the layout,
  not on the ones they play on. The same moved the subwoofer of a 2.1 layout on a 5.1 output. **If
  you applied such a calibration, run `audio-ninja routing auto`, then calibrate and apply again**; an
  exported CamillaDSP file needs exporting again. Tested with simulated outputs only.
- **Reading an IAMF file's details while another IAMF file played** (a library scan, or the next
  file in the queue) could change how the first was mixed down, or crash: libiamf's decoders
  shared data. The bundled copy is patched.
- **Some IAMF files** were refused (those with metadata between the descriptors, or parts from
  later versions of IAMF) or stopped after the first moment (those whose settings last several
  frames). After a seek in the latter, playback now starts from a point that has the settings.
- **The command line no longer crashes when its output is cut short**, as in `audio-ninja layout presets | head`: it
  ends quietly, with the exit code 141 that other commands have then. A full disk gives an error in one line.
- **A port in use is reported before the daemon says it is ready**: it said "Listening on" first and stopped after
  that. The error now names the address and `--port`.
- **The keys of the terminal screens work** (`audio-ninja tui`): `p` plays and pauses, `s` stops, `r` asks the daemon
  again, and on Calibration `c` measures or cancels and `a` uses the corrections. Before, none of them did anything.
  `p` no longer goes to the previous screen: that is `←`. The bottom line says what a key did, or why it was refused.
- **The terminal screens show your inputs and outputs**, not made-up names. `↑` and `↓` mark one, and Enter uses it.
- **Status and statistics show what is real**:
  - `GET /speakers`, `audio-ninja speaker` and the Speakers screen of the terminal list the speakers on the network
    (Audio Ninja, Snapcast, Sendspin, DLNA, Google Cast). They were always empty, and so were the counts in `/stats`,
    `/stats/sync` and part of `/stats/latency`. The ids are those of the outputs, such as `rtp:kitchen`. The app hears of
    a speaker that joins, too.
  - `GET /stats/network` is gone: its numbers were made up from the sample rate, and nothing used it.
  - The transport mode follows what is loaded. `POST /transport/mode` and `audio-ninja transport mode` only changed a
    word; they now say what to load instead. "Mixed" never existed.
  - `last_error` in the playback status no longer keeps requests that were only refused.
  - The daemon measures its processor time and memory on macOS and Windows too. On a computer with 16 KB memory pages,
    such as a Raspberry Pi 5, the memory was four times too low.
- **The API description names more of what the daemon answers**: the reasons when a calibration request is refused, a
  DLNA or Cast device that isn't known, and the `now_playing` event. `warnings` is no longer among what to send to
  `POST /zones`.
- **IAMF files with a binaural track** played the right channel on the left and nothing on the
  right.
- **Network speakers on stereo outputs lost sync after a pause or a seek**:
  `audio-ninja-speaker` counted frames wrongly on outputs with more than one channel, so from
  the second run on it played up to about 100 ms off until corrected, or kept old audio. Update
  the speakers to get the fix.
- **Core**: the null sink no longer counts underruns when the whole process or machine was paused (CI VMs do this), which made the macOS test job fail on `main`
- Desktop app build and `make dev` on a fresh clone: the icons Tauri needs were git-ignored and never committed. They are now in the repo
- Release workflow: removed orphaned `upload_url` output referencing nonexistent step
- Release workflow: checksum job now uses `v`-prefixed tag for `gh release download`
- Playback could underrun right after it started when the engine woke late from its start wait (common on macOS): the engine now moves the start time instead of skipping the late part of its buffer, and the null output starts its run when the engine starts it, not when its thread next wakes
- **A release is complete or it isn't published**: the workflow builds Linux for ARM on an ARM computer, because the Intel
  one had no ARM version of ALSA and OpenSSL and couldn't. The release page becomes public only when all five builds have
  passed and every file is on it, checksums and licences included; before, one failed build left a public release without
  them. Run by hand on a branch, the workflow builds everything and publishes nothing. The macOS builds no longer install
  three packages that the programs don't need. 
- **One version number**: the core library takes its version from the workspace like the other crates, and
  `scripts/check-version.sh` compares the three files that still have one. Pull requests fail when they differ, and a
  release stops before it builds anything if its tag has another version.
- **The systemd service keeps its setup**: it tried to write into a home folder that its user doesn't have. The setup, the
  API token and uploads are now in `/var/lib/audio-ninja`, which systemd makes, and the placeholder address is gone.
- The README's list of what to install has Git.

## [0.1.0] - 2025-12-28

This version was never published.

### Added

#### Core Audio Features
- IAMF (Immersive Audio Model and Formats) parsing and rendering
- 3D VBAP (Vector-Based Amplitude Panning) renderer with elevation support
  - Support for arbitrary speaker layouts
  - Standard presets: 2.0, 5.1, 7.1.4
  - Energy-preserving panning algorithm
- HOA (Higher-Order Ambisonics) decoder (1st/2nd/3rd order)
  - Basic, Max-rE, and In-Phase decoding modes
  - Standard layouts: stereo, 5.1, 7.1.4, cube
- HRTF binaural rendering for headphone playback
  - 4 headphone profiles: Flat, ClosedBack, OpenBack, IEM
  - KEMAR HRTF database integration
  - Spatial positioning: azimuth, elevation, distance controls
  - Automatic multi-channel to stereo downmix
- Loudness measurement and normalization (ITU-R BS.1770-4)
  - Integrated, short-term, and momentary loudness (LUFS)
  - Loudness range (LRA) measurement
  - Normalization to streaming targets
- Dynamic Range Control (DRC)
  - Speech, Music, and Cinema presets
  - Configurable threshold, ratio, attack, and release
- Headroom management with soft limiting (configurable dB, 3ms lookahead)

#### Network & Transport
- UDP/RTP audio streaming with timestamp synchronization
- mDNS service discovery for automatic speaker detection
- Forward Error Correction (FEC) with XOR encoding
- Packet loss concealment (silence, repeat, interpolate)
- Jitter buffer with adaptive latency compensation
- Clock synchronization (PTP, NTP, System)
- Multi-speaker broadcast support

#### Control & Configuration
- BLE GATT profiles for wireless speaker control
  - Speaker identity and role assignment
  - Layout configuration (azimuth, elevation, distance)
  - Calibration settings (volume trim, delay, EQ enable)
  - Pairing and connection management
- REST API daemon service (Axum, port 8080)
  - Speaker management endpoints
  - Layout configuration
  - Transport control (play/pause/stop)
  - Calibration runner
  - Real-time statistics
- Desktop GUI client (Tauri + vanilla JS)
- Command-line interface (audio-ninja-cli) with full daemon control

#### Room Calibration
- Measurement sweep generation (log sweep, MLS)
- Impulse response analysis
  - Automatic delay detection
  - Magnitude response extraction
- Filter design
  - FIR filters (linear-phase, windowed sinc)
  - IIR biquad cascades (PEQ, shelf, high/low-pass)
- DSP configuration export
  - CamillaDSP format
  - BruteFIR format

#### Infrastructure
- Cargo workspace with 4 crates (core, daemon, cli, gui)
- Comprehensive test suite (250+ tests)
  - Unit tests for all modules
  - Integration tests for transport and network
  - End-to-end CLI ↔ daemon tests
- GitHub Actions CI/CD
  - Format checking (rustfmt)
  - Linting (clippy with -D warnings)
  - Build and test automation
  - Benchmark compilation
  - Documentation building
- GitHub Actions release workflow
  - Automated binary builds for x86_64 and aarch64 Linux
  - Tarball generation with SHA256 checksums
- Performance benchmarks (Criterion)
  - VBAP rendering
  - Loudness measurement
  - Vec3 operations
- OpenAPI/Swagger REST API documentation
- Systemd service file for Linux deployment
- Apache 2.0 license with SPDX identifiers

#### Documentation
- Architecture diagrams and workflow descriptions
- API documentation with code examples
- Module-specific guides:
  - Binaural rendering (`docs/binaural_rendering.md`)
  - Loudness and DRC (`docs/loudness_drc.md`)
  - HRTF usage (`docs/hrtf.md`)
  - VBAP spatial panning (`docs/vbap.md`)
  - HOA decoding (`docs/hoa.md`)
- Contributing guidelines
- Release process documentation (`docs/RELEASE.md`)
- Build optimization notes in copilot instructions

### Known Issues
- FFmpeg codec integration uses stubs (Opus, AAC, FLAC decoding planned)
- IAMF decoder awaits libiamf/AOM reference library integration
- GUI feature set incomplete
- No Windows or macOS support yet
- Some unused variables and dead code warnings in core library

[Unreleased]: https://github.com/mr-u0b0dy/audio-ninja/compare/v0.2.0-rc.2...HEAD
[0.2.0-rc.2]: https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v0.2.0-rc.2
[0.2.0-rc.1]: https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v0.2.0-rc.1
