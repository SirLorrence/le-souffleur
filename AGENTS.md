# AGENTS.md

Instructions for agents that edit this repository. This file is the repo
standard for documentation. It applies to every Markdown file in the repo
except where a file says otherwise. It also defines how to write new docs.

This project writes documentation in a controlled English, in the spirit of
[ASD-STE100](https://www.asd-ste100.org) (Simplified Technical English), and
in plain human prose (no AI filler). It is an adaptation of the standard, not
the official dictionary. When a rule here and common sense disagree, keep the
text clear and say so in your PR.

## Scope

- `README.md`, `docs/*.md`, `frontend/vendor/README.md`, and new docs: the full
  standard applies.
- `NOTES.md`: a personal engineering log. Do not apply the standard to it.
  Keep the author's voice. Fix only facts that are wrong.
- `extension/lib/`: build output (gitignored). Never edit it. Edit the source
  in `frontend/` or `extension/build.sh`, then rebuild.
- Code blocks, commands, paths, URLs, versions, config keys, and quoted UI
  strings are literal data. Do not restyle them.
- `NOTES.md` and git history are records. Do not rewrite old entries to match
  the standard.

## Rules for every sentence

1. Keep sentences short. Aim for 20 words or fewer for an instruction and 25
   for a description. Split longer ones. Do not drop information to do it.
2. Use the imperative mood for instructions: "Run the installer." One
   instruction per sentence.
3. Use the active voice. Name the actor. Use "the installer copies
   files", not "files are copied".
4. Use the articles `a`, `an`, `the`. Do not drop them.
5. Use one term per concept, every time. Do not rotate synonyms. This repo
   uses: `the server`, `the frontend`, `the extension`, `the tray`
   (`souffleur-tray`), `the helper` or `souffleur-speak`, `engine`
   (Kokoro, Kitten-TTS), `voice id`, `the model cache`. Do not introduce
   `service`, `daemon`, `backend`, `voice identifier`, etc.
6. Use plain, common words. Write `use`, not `utilize`. Write `start`, not
   `commence`. Write `before`, not `prior to`. Write `for example`, not
   `e.g.`; write `that is`, not `i.e.`. No `simply`, no `just`, no
   `actually`, no `basically`.
7. Use US spelling (`normalization`, `license`). Keep the spelling that is
   already established in a quoted UI string or an external name.
8. No em-dash interruptions in prose. Use a period, a comma, or parentheses.
   Ranges like `0.25–4.0` keep the en dash. Code keeps its dashes.
9. No semicolon chains. Use two sentences.
10. Numbers with units use numerals: `8000`, `24 kHz`, `~330 MB`.

## Rules for structure

- Headings use sentence case. Headings say what the section is about, not a
  slogan. One `#` title per file.
- One idea per paragraph. Put steps in numbered lists, options in bullet lists,
  parallel data in tables.
- Put conditions before the command: "If the server is running, stop it first.
  Then run `./dev.sh`."
- Prefer a warning before the dangerous step, not after.
- Keep line width near 80 columns. Do not hard-wrap code blocks.

## Humanizer rules (no AI tells)

Apply these on top of the rules above:

- Do not write "not X, but Y" constructions, one-line dramatic closers, or
  staged openers ("Here's the thing:", "Let's dive in").
- No forced triads. If a list has two real items, write two.
- No stock words: `delve`, `testament`, `landscape`, `robust`, `seamless`,
  `leverage`, `moreover`, `additionally`, `furthermore`, `underscore`,
  `showcase`.
- No decorative bold. Bold is for UI labels and terms a reader must find
  again, not for emphasis on every noun.
- No chatbot residue ("Great question", "Let me know if..."). Docs speak to
  the reader, not to a chat log.
- Do not inflate significance ("crucial", "game-changing"). State the fact.
- Keep the author's deliberate voice if one exists. This repo's docs are
  plain, direct, and technical. Match that, not a brochure tone.

## Facts you may not change

- Paths, ports, commands, flags, hashes, model names, file names, versions.
- Numbers and quantities. If a number looks wrong, ask; do not round it.
- The meaning of what the reader must do. You may shorten, split, and
  reorder, but the steps, warnings, and preconditions stay.
- Quotations, including UI strings in quotes.

## Checklist for any doc change

1. Read the file top to bottom after editing. Fix sentences you broke.
2. Search the file for `—`, ` e.g.`, ` i.e.`, `utilize`, `simply`, `just`.
3. Check every link path still exists.
4. Check code fences still open and close, and were not restyled.
5. Run a spellcheck if your editor has one. Keep `NOTES.md` as it was.
6. Say in the commit message or PR what you changed and why.

## References

- ASD-STE100, Simplified Technical English (official site: asd-ste100.org).
  This file adapts its writing rules. It does not reproduce the controlled
  dictionary, and it does not claim conformance.
- The `humanizer` skill in this toolchain covers the "no AI tells" half.
