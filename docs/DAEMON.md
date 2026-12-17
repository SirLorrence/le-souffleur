# souffleur-speak — read the selection in any app

`souffleur-speak` reads the **primary selection** (the text you highlighted — nothing is
copied, the clipboard is untouched), POSTs it to the local server, and plays the
audio through PipeWire. Press the hotkey again while it speaks: playback stops.

## Requirements
- KDE Plasma 6 on Wayland (CachyOS default)
- `wl-clipboard` → `sudo pacman -S wl-clipboard`
- PipeWire → `pw-play` (package `pipewire-audio` on Arch)
- the le souffleur server running (`./dev.sh`)

## Build + install
```bash
cd server && cargo build --release --bin souffleur-speak
mkdir -p ~/.local/bin
cp target/release/souffleur-speak ~/.local/bin/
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
souffleur-speak --server http://127.0.0.1:8000
```

## Troubleshooting
- **"nothing selected"** → `wl-clipboard` missing, or the app doesn't expose the primary
  selection. Try `wl-paste --primary --no-newline --type text` in a terminal.
- **"server unreachable"** → `./dev.sh` isn't running.
- **no sound, no error** → check `pw-play` on its own:
  `ffmpeg -f lavfi -i sine=frequency=440:duration=1 -f wav - | pw-play -`