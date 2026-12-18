# souffleur-speak — read the selection in any application

`souffleur-speak` reads the primary selection (the text that you highlighted;
nothing is copied, the clipboard is untouched), sends it to the local server,
and plays the audio through PipeWire. If you press the hotkey while it is
speaking, playback stops.

## What you need

- COSMIC or KDE Plasma on Wayland
- `wl-clipboard`: `sudo pacman -S wl-clipboard`
- PipeWire with `pw-play` (package `pipewire-audio` on Arch)
- The le souffleur server running (`./dev.sh`)

## Build and install

```bash
cd server && cargo build --release --bin souffleur-speak
mkdir -p ~/.local/bin
cp target/release/souffleur-speak ~/.local/bin/
```

Make sure `~/.local/bin` is on your `PATH`.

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

1. Highlight text in any application.
2. Press `Meta+Alt+S`. The program speaks the text.
3. Press `Meta+Alt+S` again. The program stops.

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
`kitten:eleanor-en` or `kitten:camille-fr`. The Rust server loads 118 Kitten
voices across 16 languages (the tiny family; they run on the CPU). The server
always loads the `kitten-tts-2-mini` files from
`~/.cache/le-souffleur/kitten-tts-2-mini`. The pico and nano tiers are not
selectable at run time. The tiny family sizes on disk are: pico 14 MB, nano
24 MB, mini 89 MB. All three are Apache-2.0.

The Rust server runs on the CPU by default. If you build it with
`--features cuda`, you can set `SOUFFLEUR_DEVICE=cuda` to use the GPU. See
README.md.

## Troubleshooting

- **The hotkey does nothing.** The trigger may already belong to another
  shortcut. On KDE, `Meta+Alt+S` belongs to "Toggle Screen Reader On and Off"
  by default. Clear that binding first (search for "screen reader" in the
  shortcut list). COSMIC has no such conflict.
- **"nothing selected".** `wl-clipboard` is missing, or the application does
  not expose the primary selection. Try
  `wl-paste --primary --no-newline --type text` in a terminal.
- **"server unreachable".** `./dev.sh` is not running.
- **No sound, and no error.** Check `pw-play` on its own:
  `ffmpeg -f lavfi -i sine=frequency=440:duration=1 -f wav - | pw-play -`
