---
title: Home Assistant
---

Audio Ninja can show up in [Home Assistant](https://www.home-assistant.io) as a device. Your dashboards and automations
can then play, pause and stop it, set the volume, choose the source and turn [receivers](listen/receivers.md) on and off.

:::caution[Status: tested in simulation only]
Tested with Home Assistant 2026.12.3 and the Mosquitto 2.0 broker on the same computer as the daemon, with simulated
sound. Not tried yet: a Home Assistant on a machine of its own, and real speakers.
:::

## What you need

- The daemon [running](get-started/quick-start.md)
- An MQTT broker, through which the two talk. Most Home Assistant installations with MQTT devices have one
- A network you trust: the connection [isn't encrypted](#who-can-control-it)

## Connect it

1. **In Home Assistant**, set up MQTT if you haven't. Install the **Mosquitto broker** app, which used to be called an
   add-on, then add the **MQTT** integration under **Settings → Devices & services**. Home Assistant's
   [MQTT page](https://www.home-assistant.io/integrations/mqtt/) has the details.
2. **Make a login for Audio Ninja.** With the Mosquitto broker app, any Home Assistant user works, so add one for it
   under **Settings → People → Users**.
3. **On the daemon's computer**, connect. The command asks for the password:

   ```bash
   audio-ninja mqtt connect homeassistant.local --username audio-ninja
   ```

The app can't do this step yet. The daemon remembers the broker, and connects again by itself after a restart of either
side.

## Check it worked

The command ends with:

```text
Connected to homeassistant.local
Home Assistant shows it under Settings > Devices & services > MQTT, as "Audio Ninja".
```

`audio-ninja mqtt status` says later whether it is still connected and, if not, why.

## What you see

The device has a sensor that says what it does, buttons for play, pause and stop, the volume, the source, the title,
artist and cover, a switch for each receiver, and two sensors that show problems.
[Entities and MQTT topics](home-assistant/entities-and-topics.md) lists them all.

### As one media player

Home Assistant shows these as separate entities. You can
[combine them into one media player](home-assistant/media-player.md).

## If something is wrong

- **"the broker refused the user name or password"** → the login is wrong → run the command of step 3 again.
- **"Not connected to …"** → the broker isn't running, or the address is wrong → check both. The daemon keeps trying.
- **`homeassistant.local` isn't found** → your network doesn't pass on such names → use Home Assistant's IP address.
- **Everything reads "unavailable"** → the daemon stopped or lost the network → start it again.
- **A new input is missing from the sources** → the list is made when the daemon or Home Assistant starts → restart one
  of them.

## Disconnect it

```bash
audio-ninja mqtt off
```

This takes the device out of Home Assistant too. If the daemon can't reach the broker at that moment, the device stays
there as "unavailable": delete it in Home Assistant then.

## Who can control it

**Anyone who can publish on the broker can control Audio Ninja**, without its code: play, stop, change the volume,
start a live input and turn receivers on. Anyone who can read from the broker sees what plays. So:

- Give the broker a password, and give logins only to what you trust. Brokers can also limit what each login may write
  (`acl_file` in Mosquitto).
- Use it at home and not over the internet, with a password you use nowhere else. Audio Ninja doesn't do MQTT over TLS
  yet, so the user name and password cross your network readable.

The daemon keeps the password in `mqtt-password` next to the setup file, readable only by you on Linux and macOS. It is
never in the setup file, the log or the API's answers. If you change the broker or the user name, the daemon forgets the
password, so that it never goes to a broker you didn't give it for.

## Settings and topics

Two daemons on one broker, and MQTT without Home Assistant: see
[Entities and MQTT topics](home-assistant/entities-and-topics.md#settings).
