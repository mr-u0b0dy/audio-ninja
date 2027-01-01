---
title: Update Audio Ninja
---

Audio Ninja tells you when a newer version is out, and how to get it on your system. It downloads and installs nothing by
itself, because its packages aren't signed yet.

:::caution[Status: tested with made-up releases only]
Nobody has reported updating from one real release to the next yet.
:::

## Which version a page is about

These pages describe the newest code, which can be ahead of the newest version to download. A page or a step that
needs a certain version says so, such as "newer than 0.2.0-rc.2". Nearly everything without such a remark is in
0.2.0-rc.1, the first version, too. The lists of [commands](../reference/command-line.md),
[options](../reference/configuration.md#daemon-options) and [API calls](../api/reference.md) are those of the newest
code: add `--help` to a command to see what yours knows.

`audio-ninja --version` says which one you have, and so does **About** under **Settings** in the app. The
[changelog](../../../../../CHANGELOG.md) has what each version brought.

If you need something that no version on the [releases page](https://github.com/mr-u0b0dy/audio-ninja/releases) has yet,
[build Audio Ninja](install.md#build-it) yourself: that has everything on these pages. For Android there are
[test builds](../android/index.md#test-builds).

## Where you see it

- **In the app**: a line at the top of every view says that a newer version is out. **How to update** leads to **Updates**
  under **Settings**, with the steps for your system and a link to the release page. **Not now** puts the line away on that
  device, until an even newer version is out.
- **On the command line**: `audio-ninja updates status` says the same, and `audio-ninja status` mentions it.

It is about the version on the daemon's computer, also when you open the app on a phone. If you have a test version, such
as `0.2.0-rc.1`, you also hear of newer test versions. Otherwise you hear only of finished ones.

## Look now

In the app, open **Settings** and press **Check now** under **Updates**. On the command line:

```bash
audio-ninja updates check
```

## Update

Download the new file from the [release page](https://github.com/mr-u0b0dy/audio-ninja/releases) on the daemon's
computer. **Updates** names the right one. Your setup stays.

- **Debian and Ubuntu, Fedora, Arch**: run the command that **Updates** shows, in the folder of the file. If you have the
  `audio-ninja-desktop` package, do the same with its new file.
- **The installer for Windows or macOS**: open the new one.
- **An unpacked file**: stop the daemon, put the new files in the place of the old ones, and start it again.
- **The image for Raspberry Pi**: [with SSH, or a new card](../speakers/raspberry-pi.md#keep-it-up-to-date).
- **Built from the source code**: [build it again](install.md#update-it).

A [network speaker](../speakers/network-speakers.md) on another computer doesn't look for newer versions. Update it in
the same way.

## What GitHub learns

The daemon asks GitHub a minute after it starts, and then once a day. If that fails, it tries again after an hour. The
app and the command line only ask the daemon.

The request says that it comes from Audio Ninja, and nothing about you, your setup or your version. Like every website,
GitHub sees the internet address of your home.

## Turn it off

In the app, turn off **Look for a newer version once a day** under **Settings → Updates**. On the command line:

```bash
audio-ninja updates off
```

**Check now** still works. To turn it off for good, whatever the app says, start the daemon with `--no-update-check`.

## If something is wrong

- **"GitHub can't be reached"** → the daemon's computer has no way to the internet → nothing else in Audio Ninja depends
  on it. Look again when it is online.
- **"GitHub takes no more requests from this network for now"** → too many programs at your home have asked it → wait an
  hour.
- **The switch can't be turned on** → the daemon was started with `--no-update-check` → take that out of
  [its options](background-service.md#give-it-options).
