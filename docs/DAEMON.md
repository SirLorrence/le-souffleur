# souffleur-speak and souffleur-tray: the desktop half

`souffleur-speak` reads the primary selection (the text that you highlighted;
the clipboard is untouched), sends it to the local server, and plays the audio
through PipeWire. If you press the hotkey while it is speaking, playback stops.

`souffleur-tray` puts le souffleur in the system tray (COSMIC status area, or
the KDE system tray). It offers an enable/disable toggle, a voice menu, a
speed menu, and a one-off "Read selection". With souffleur enabled it shows
the amber Souffleur Amber state icon (idle outline block, buffering = one
breath ring, speaking = two rings). When disabled it shows a red dot instead.

Both read `~/.config/souffleur/config.toml`; `souffleur config` edits it from
a terminal. The installer (`./install.sh`) sets all of this up; the manual
steps below are for reference.

## What you need

- COSMIC or KDE Plasma on Wayland
- `wl-clipboard`: `sudo pacman -S wl-clipboard`
- PipeWire with `pw-play` (package `pipewire-audio` on Arch)
- The le souffleur server running (the systemd user service, or `./dev.sh`)

## Install

The recommended way is the installer at the repository root:

```bash
./install.sh
```

It builds the binaries and installs `souffleur`, `souffleur-speak` and
`souffleur-tray` into `~/.local/bin`. It lets you pick a default voice and
speed. It can also install a systemd user unit
(`souffleur-server.service`) that starts the server at login.

By hand instead:

```bash
cargo build --release            # workspace root; binaries land in target/release/
mkdir -p ~/.local/bin
cp target/release/souffleur-speak target/release/souffleur-tray target/release/souffleur ~/.local/bin/
```

Make sure `~/.local/bin` is on your `PATH`.

## The config file

`~/.config/souffleur/config.toml`:

```toml
voice_id = "kitten:otis-en"   # or "af_heart" for Kokoro; "kitten:" prefix routes to Kitten
speed = 1.0                   # 0.75 – 2.0; sent to the synthesizer, not the player
enabled = true                # false: hotkey and tray "Read selection" do nothing
```

Change it with `souffleur config` (interactive picker fed by `/tts/providers`)
or with the tray menu. Kitten voice ids need the `kitten:` prefix; plain ids
route to Kokoro. The file is re-read on every run, so edits take effect on the
next read.

## The tray

`souffleur-tray` shows a dot in the status area: green = le souffleur is
enabled, red = disabled. Click it to open the menu:

- **Enabled / Disabled**: the master switch. Disabled means the hotkey and
  "Read selection" do nothing. The icon flips immediately.
- **Voice / Speed**: the same settings as `souffleur config`.
- **Read selection**: the same as the hotkey.
- **Quit**: exits the tray.

While the daemon is synthesizing, the tray briefly shows a refresh icon and
"le souffleur — buffering…" (it polls `$XDG_RUNTIME_DIR/souffleur-speak.state`).

The tray starts with the desktop via `~/.config/autostart/souffleur-tray.desktop`
(written by the installer). On COSMIC the status-area applet must be in the
panel; it is by default.

## The server as a systemd user service

The installer can write `~/.config/systemd/user/souffleur-server.service` and
enable it. Check it with:

```bash
systemctl --user status souffleur-server
journalctl --user -u souffleur-server -f
```

Port 8000 is exclusive: stop the service before running `./dev.sh`, or the
dev server dies with `AddrInUse` (this was the cause of the first failed
start after install). Likewise, a stale manual server makes the service fail
with `start-limit-hit`. `systemctl --user reset-failed souffleur-server`
clears that.

## The browser extension and the native messaging host

The extension prefers to talk to the server on `localhost:8000`. When the
server is not running, the browser cannot start it by itself. So the
installer can also register a **native messaging host**, `souffleur-native-host`:
a tiny binary the extension calls to start the server on demand.

How it works:

1. The extension probes `http://localhost:8000/tts/providers`.
2. If nothing answers, it calls the host over Chrome's native messaging API
   (`ensure-server`).
3. The host checks the port; if it is free, it spawns `souffleur-server`
   detached (`setsid`), waits up to 20 s for the port to answer, and replies.
   A second server is never started. If the probe succeeds, the host reports
   `started: false`.
4. If the host is not installed, or the server cannot be started, the
   extension falls back to the engines that run inside the browser: the
   in-browser Kitten-TTS 2 engine (no WebGPU needed), then the in-browser
   Kokoro engine (WebGPU, vendored model code). If both fail, it uses
   Web Speech. On such a device English Kitten-TTS 2 voices work offline
   from the model files bundled in the release zip; other Kitten languages
   download a small voice table (a few MB) from Hugging Face on first use
   and are cached in the browser; see the README section
   "The Chrome extension" for the details.

`souffleur install` registers the host when you keep the "Native messaging
host" option selected. It writes `com.souffleur.host.json` to every browser
config directory that exists on the machine:

- `~/.config/google-chrome/NativeMessagingHosts/`
- `~/.config/chromium/NativeMessagingHosts/`
- `~/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts/`
- and the matching `~/.var/app/<app-id>/…` paths for flatpak browsers

The extension's ID is pinned by the `key` in `extension/manifest.json`, so the
host manifest's `allowed_origins` always matches. For a browser the installer
does not cover, write `com.souffleur.host.json` into that browser's
`NativeMessagingHosts` directory:

```json
{
  "name": "com.souffleur.host",
  "description": "le souffleur native host — lets the browser extension start the local server",
  "path": "/home/you/.local/bin/souffleur-native-host",
  "type": "stdio",
  "allowed_origins": ["chrome-extension://nhakcjciojedgddmcopgmbcnbefnmfoi/"]
}
```

The host logs the server it spawns to `~/.cache/le-souffleur/server.log`. To
check the host without a browser:

```bash
printf '\x06\x00\x00\x00{"cmd":"ping"}' | souffleur-native-host
# -> {"ok":true,"pong":true,"version":"…"}
```

`SOUFFLEUR_SERVER_BIN` overrides which binary the host spawns (default: the
`souffleur-server` next to the host, for example `~/.local/bin/souffleur-server`).
The spawned server inherits the host's environment plus
`SOUFFLEUR_PORT` set to the port from the request.

## COSMIC hotkey

Settings → Keyboard → Custom Shortcuts → **Add a shortcut**:

| Field | Value |
|---|---|
| Shortcut | `Super+Alt+S` (shown as `Meta+Alt+S`) |
| Command | `souffleur-speak` |

COSMIC stores custom shortcuts in
`~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom`:

```
(
    modifiers: [
        Super,
        Alt,
    ],
    key: "s",
): Spawn("souffleur-speak"),
```

## KDE Plasma 6 hotkey

System Settings → Keyboard → Shortcuts → **Add New…** → *Command or Script*

| Field | Value |
|---|---|
| Name | le souffleur: read selection |
| Command | `souffleur-speak` |
| Trigger | `Meta+Alt+S` |

## Use

1. Highlight text in any application.
2. Press `Meta+Alt+S`. The program speaks the text.
3. Press `Meta+Alt+S` again. The program stops.

## Flags

```bash
souffleur-speak                 # primary selection (default)
souffleur-speak --clip          # the clipboard instead
souffleur-speak --voice af_bella
souffleur-speak --voice kitten:eleanor-en
souffleur-speak --speed 1.5     # overrides config.toml speed
souffleur-speak --server http://127.0.0.1:8000
```

With no `--voice`/`--speed`, the values come from `config.toml`
(`souffleur config` or the tray change them).

## Kitten-TTS 2 voices

Kitten voices use the form `kitten:<key>-<language>`, for example
`kitten:eleanor-en` or `kitten:camille-fr`. The Rust server loads 118 Kitten
voices across 16 languages (the tiny family; they run on the CPU). The server
always loads the `kitten-tts-2-mini` files from
`~/.cache/le-souffleur/kitten-tts-2-mini`. The pico and nano tiers are not
selectable at run time. The tiny family sizes on disk are: pico 14 MB, nano
24 MB, mini 89 MB. All three are Apache-2.0.

The Rust server runs on the CPU by default. If you build it with
`--features cuda`, you can pick `cuda` in the tray widget's Device menu (or set
`device = "cuda"` in the config file / `SOUFFLEUR_DEVICE=cuda`) to use the
GPU. The switch takes effect on the next synthesis, no restart needed. See
README.md.

## Troubleshooting

- **The hotkey does nothing.** The trigger may already belong to another
  shortcut. On KDE, `Meta+Alt+S` belongs to "Toggle Screen Reader On and Off"
  by default. Clear that binding first (search for "screen reader" in the
  shortcut list). COSMIC has no such conflict.
- **The hotkey does nothing, and no error appears.** le souffleur is disabled:
  the tray shows a red dot (or `enabled = false` in `config.toml`). Enable it
  in the tray menu.
- **"nothing selected".** `wl-clipboard` is missing, or the application does
  not expose the primary selection. Try
  `wl-paste --primary --no-newline --type text` in a terminal.
- **"server unreachable".** The server is not running. Check
  `systemctl --user status souffleur-server`, or start `./dev.sh` (stop the
  service first). From the browser extension, the same symptom means the
  fallback chain is active. The extension tried the native messaging host
  (see "The browser extension and the native messaging host"), then the
  in-browser Kokoro engine, then Web Speech.
- **"server said 422 Unprocessable Entity".** The configured voice id is not
  known to the server, for example a Kitten voice without the `kitten:` prefix.
  Re-pick the voice with `souffleur config` or the tray.
- **No sound, and no error.** Check `pw-play` on its own:
  `ffmpeg -f lavfi -i sine=frequency=440:duration=1 -f wav - | pw-play -`
- **The tray icon is missing.** On COSMIC the status-area applet must be in the
  panel (it is by default). On KDE the icon lives in the system tray. The tray
  paints its own ARGB pixmaps (amber idle/buffering/speaking states; a red dot
  when disabled), so no themed icons are needed.
