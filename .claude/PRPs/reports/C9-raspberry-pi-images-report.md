# Report: C9 Raspberry Pi images

- **Plan**: [C9-raspberry-pi-images.plan.md](../plans/completed/C9-raspberry-pi-images.plan.md)
- **Branch**: `feat/C9-raspberry-pi-images`
- **Status**: built and tested in CI on an emulated Raspberry Pi 3. Nobody has tried a real one, and nothing is
  published

## What was built

- **`audio-ninja-speaker-for-raspberry-pi.img.xz`**: a Raspberry Pi that is one speaker of the room. It looks for the
  daemon by itself, and can keep its card read-only.
- **`audio-ninja-for-raspberry-pi.img.xz`**: a Raspberry Pi that runs the daemon, with the app for every device in the
  network that has the code, and with the ports for network speakers open.
- **`audio-ninja.toml` on the card** sets the Wi-Fi, the country, the name, the sound board (34 names), the address of
  the daemon and an SSH key. `audio-ninja-status.txt` next to it says how the last start went, and what is wrong in
  the file.
- **A setup Wi-Fi with one page** opens when there is no network and closes after setup or after 30 minutes.
- **Two workflows**: `raspberry-pi.yml` builds and tests, and `raspberry-pi-release.yml` adds the images, the list of
  what is in them, the source code and the checksums to a release that is already public.

## Decisions

- **The published Raspberry Pi OS Lite, changed on an ARM runner**, and not `pi-gen` or `rpi-image-gen`. It takes a
  minute in place of half an hour, and everything but our part is what Raspberry Pi has tested. The checksum of the
  image is in `build.sh`; the images take each update there is on the day they are built.
- **No update from a package repository**, which the card asked for: there is none, and making one is a publication of
  its own. Debian's security updates install themselves, and Audio Ninja is updated with its `.deb` over SSH or with a
  new card. The docs say so.
- **Nobody has a password.** `pi` can log in with an SSH key from the file and with nothing else. The daemon runs in an
  account that can neither log in nor become root.
- **The setup Wi-Fi has a password that each Pi makes up**, on its screen and in a file on the card. A password that
  is the same in every image would let neighbours read the Wi-Fi password that somebody types into the page.
- **The Wi-Fi password is overwritten in place** in `audio-ninja.toml`, so that it isn't left in free space either. A
  memory card may still keep an old copy inside that no computer can read in the normal way.
- **The file is read at each start**, so changing it later works like the first time.
- **Raspberry Pi's own outputs are switched off when a sound board is chosen**, so the board is the only sound card.
- **The source code of all packages goes next to the images**, because the GPL asks for it from the same place. Firmware
  without source code is left out. Raspberry Pi Connect isn't open source, so it isn't in the images.
- **The images come after a release**, in a workflow of their own, and only if the text of the release page names them.

## What was tested

- The setup program: 45 unit tests, for the file, the page, the setup Wi-Fi, the sound boards and read-only.
- Both images on an emulated Raspberry Pi 3 with the Pi's own kernel, two simulated Wi-Fi radios and a simulated
  sound card (`packaging/raspberry-pi/test/`). CI repeats this when the images change.
- Speaker image: the board from the file gets its line in `config.txt` and a restart. Without a Wi-Fi in the file it
  opens the protected setup Wi-Fi. A simulated phone joins, is sent to the page, gets told about a wrong password and
  saves the right one. The Pi restarts, joins that Wi-Fi, and a daemon there finds the speaker. With `read_only = true`
  it starts with its card locked and is found again.
- Daemon image: it joins the Wi-Fi from the file, the card shows its address and code, the app opens from another
  computer, and the API answers 401 without the code and 200 with it. SSH takes the key and offers no password.
- Both: only the expected ports are open, `pi` has no password, no service fails, the file system fills the card, and
  the Wi-Fi password is nowhere on the partition that every computer can read, free space included.
- The source code of the GPL programs in both images: 1.3 GB, under GitHub's limit of 2 GB for one file.

## Not tested

- A real Raspberry Pi of any model, and how long it takes to start
- Any sound board: the emulator has none, so only that Raspberry Pi OS has the kernel's file for each one in the list
- The Wi-Fi chip of a Pi as a setup Wi-Fi, and whether phones open the setup page by themselves
- A screen, and the QR codes on it
