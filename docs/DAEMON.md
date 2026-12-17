# souffleur-speak — read the selection in any app

`souffleur-speak` reads the **primary selection** (the text you highlighted — nothing is
copied, the clipboard is untouched), POSTs it to the local server, and plays the
audio through PipeWire. Press the hotkey again while it speaks: playback stops.

## Requirements
- COSMIC or KDE Plasma on Wayland
- `wl-clipboard` → `sudo pacman -S wl-clipboard`
- PipeWire → `pw-play` (package `pipewire-audio` on Arch)
- the le souffleur server running (`./dev.sh`)

## Build + install
```bash
cd server && cargo build --release --bin souffleur-speak
mkdir -p ~/.local/bin
cp target/release/souffleur-speak ~/.local/bin/
```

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
| Name | le souffleur — read selection |
| Command | `souffleur-speak` |
| Trigger | `Meta+Alt+S` |

## Use
1. Highlight text in any app.
2. Press `Meta+Alt+S` — it speaks.
3. Press again — it stops.

## Flags
```bash
souffleur-speak                 # primary selection (default)
souffleur-speak --clip          # the clipboard instead
souffleur-speak --voice af_bella
souffleur-speak --voice kitten:eleanor-en
souffleur-speak --server http://127.0.0.1:8000
```

## Kitten-TTS 2 voices
Kitten voices use the form `kitten:<key>-<language>`, for example
`kitten:eleanor-en` or `kitten:camille-fr`. The Rust server loads 118 Kitten voices
across 16 languages (the tiny family, CPU/ONNX — no GPU needed). To load a
different tier instead of the default mini, set the environment variable for the
server:

```bash
SOUFFLEUR_KITTEN_MODEL=KittenML/kitten-tts-2-nano ./dev.sh
```

Tiny family sizes on disk: pico 14 MB, nano 24 MB, mini 89 MB. All three are
Apache-2.0.

The Rust server runs on the CPU by default. If you built it with
`--features cuda`, you can set `SOUFFLEUR_DEVICE=cuda` to use the GPU; see
README.md.

## Troubleshooting
- **hotkey does nothing** → the trigger may already belong to another shortcut.
  On KDE, `Meta+Alt+S` belongs to "Toggle Screen Reader On and Off" by default;
  clear that binding first (search "screen reader" in the shortcut list). COSMIC
  has no such conflict.
- **"nothing selected"** → `wl-clipboard` missing, or the app doesn't expose the primary
  selection. Try `wl-paste --primary --no-newline --type text` in a terminal.
- **"server unreachable"** → `./dev.sh` isn't running.
- **no sound, no error** → check `pw-play` on its own:
  `ffmpeg -f lavfi -i sine=frequency=440:duration=1 -f wav - | pw-play -`