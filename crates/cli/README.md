# Audio Ninja command line

`audio-ninja` controls the Audio Ninja daemon from a terminal.

```bash
cargo install --path crates/cli
audio-ninja status
audio-ninja layout set 5.1
audio-ninja transport load-file /home/you/Music/song.flac
audio-ninja transport play
```

The daemon has to be running: see the [quick start](https://mr-u0b0dy.github.io/audio-ninja/get-started/quick-start/).
For one on another computer, give its address and its
[API token](https://mr-u0b0dy.github.io/audio-ninja/reference/configuration/#remote-access-and-the-api-token):

```bash
export AUDIO_NINJA_TOKEN=paste-the-token-here
audio-ninja --daemon http://192.168.1.20:8080 status
```

The token of the daemon on this computer is read from its file when it asks for one, and never sent to another
computer.

- **[Every command](https://mr-u0b0dy.github.io/audio-ninja/reference/command-line/)**, or
  `audio-ninja <command> --help`
- **[Terminal screens](https://mr-u0b0dy.github.io/audio-ninja/reference/terminal-ui/)**, which `audio-ninja tui` opens

Many commands print JSON, always or with `--json`, for scripts:

```bash
audio-ninja transport status | jq -r .state
audio-ninja layout list --json | jq -r '.layouts[].name'
```

After changing a command, write its page again: `UPDATE_DOCS=1 cargo test -p audio-ninja-cli command_line_page`.
A test fails until you do.
