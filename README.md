# Shirusu 記す

A fast, light text editor for Linux, inspired by [Notepad++](https://notepad-plus-plus.org/):
the same familiar toolbar, shortcuts and line tools, rebuilt from scratch in Rust with a
modern interface.

It is designed first and foremost to work with
[matugen](https://github.com/InioX/matugen). The whole editor, syntax highlighting included,
takes its colours from your matugen palette and changes with your wallpaper while it is
running.

*Shirusu* (記す) is Japanese for "to write down".

## Highlights

- **Matugen colours everywhere:** window, tabs, menus and code, updated live.
- **Markdown viewer:** switch any Markdown file between plain text and a formatted view.
- **Familiar:** Notepad++ style toolbar, shortcuts and line operations.
- **Opens almost anything:** 200 languages and nearly every text encoding.
- **Keeps your work:** unsaved tabs come back after a restart.

## Matugen colours

Shirusu uses the first of these files it finds:

1. `~/.config/shirusu/colors.json`
2. `~/.cache/ryoku/colors.json` (on Ryoku this already exists, so there is nothing to set up)
3. `~/.config/matugen/generated/shirusu-colors.json`

If there is none, it uses a built-in palette.

To set it up, copy the template from this repository:

```sh
mkdir -p ~/.config/matugen/templates ~/.config/shirusu
cp packaging/matugen/shirusu-colors.json ~/.config/matugen/templates/
```

Then add it to `~/.config/matugen/config.toml`:

```toml
[templates.shirusu]
input_path = "~/.config/matugen/templates/shirusu-colors.json"
output_path = "~/.config/shirusu/colors.json"
```

The next time matugen runs, Shirusu picks up the new colours without a restart. Syntax colours
are derived from the same palette, so code always matches the rest of your desktop.

## Markdown viewer

Open a Markdown file and a **Markdown view: Plain text | Reading view** switch appears at the
right of the toolbar. Click it, or press **Ctrl+E**, to change between the two:

- **Plain text** is the normal editor, showing the raw Markdown.
- **Reading view** shows the page formatted, in a centred column. You can tick
  task boxes there, which changes `[ ]` in the text (save as usual); for any other edit, switch
  back.

Reading view is meant to show whatever people put in Markdown files, in your theme's colours:

| | |
|---|---|
| **Standard and GitHub Markdown** | Headings, bold, italic, ~~struck~~, lists, task lists, quotes, tables with aligned columns, footnotes, bare links, `:emoji:` names, `> [!NOTE]` alerts |
| **HTML inside Markdown** | Centred headers and logos, `<details>` that fold, `<table>`, `<kbd>`, `<sub>`, `<sup>`, `<mark>`, `<br>`, image sizes, `<picture>` for light and dark themes |
| **Code** | Coloured by language, with a copy button; long lines scroll |
| **Formulas** | `$inline$`, `$$display$$`, ` ```math `, and `\(...\)`, `\[...\]` |
| **Diagrams** | ` ```mermaid ` flowcharts, sequence, class, state, pie and Gantt charts and more |
| **Pictures** | PNG, JPEG, GIF and WebP (also animated), BMP, SVG, embedded `data:` images |
| **Obsidian** | `[[links]]`, `[[Note#Part\|text]]`, `![[picture.png\|300]]`, `![[Note#Part]]` shown in place, foldable callouts, `==highlight==`, `%%comments%%`, `#tags`, front matter as a table |
| **Others** | Definition lists, `H~2~O`, `x^2^`, `^[inline notes]`, `[TOC]`, `:::note` boxes |

Links to other notes open in a tab, and `#heading` links jump there. Links to web pages open in
your browser. Links to other files show where they lead and ask first, and files that could run
code are not opened. Scripts in a page never run.

Pictures on the web are not loaded until you click **Show them**, because loading them tells
those websites that you opened the page. **Always show** turns that question off
(`web_images` in the settings file).

## Install

There are no ready-made downloads yet, so you build it yourself. You need Linux, a recent stable
[Rust](https://rustup.rs) and a C compiler.

```sh
git clone https://github.com/MezaCode/shirusu.git
cd shirusu
./install.sh                # ~/.local/bin/shirusu + app-menu entry + icon
./install.sh --set-default  # also make it the default for the text types in shirusu.desktop
```

## Features

- **Files:** tabs, lazy session restore, unsaved work backed up every 7 s and kept
  across restarts (like Notepad++'s session snapshot), recent files, reopen closed
  tab, drag & drop, single window (`shirusu file` opens in the running window;
  `shirusu --new-window` for another), reload when changed on disk, banner when changed
  while you have edits, a question before replacing a version you have not seen, atomic
  saves that keep file permissions.
- **Encodings:** auto-detects UTF-8, UTF-8 BOM, UTF-16 LE/BE (with or without BOM) and
  every legacy charset browsers know (Windows code pages, ISO-8859-x, KOI8, Shift_JIS,
  EUC-JP, ISO-2022-JP, GBK, GB18030, Big5, EUC-KR, Mac…). Convert to, or reopen with, any of
  them. Refuses to save characters the chosen encoding cannot store.
- **Line endings:** detects CRLF / LF / CR (and mixed) and keeps or converts them.
- **Languages:** 200 grammars (Sublime syntaxes via syntect + bat's set), detected by
  file name, extension or `#!` line. Highlighting is incremental and time-budgeted, so
  it never blocks typing.
- **Editing:** undo/redo with word grouping, smart Home, auto-indent, Tab/Shift+Tab
  block indent, overwrite mode, word wrap, whitespace view, indent guides, bracket
  matching, smart highlight of the selected word, copy/cut whole line without a
  selection, control characters shown as `NUL`/`ESC` badges.
- **Notepad++ operations:** duplicate / delete / move lines, toggle comment, case
  conversion, sort (asc / desc / numeric), reverse, remove duplicates, remove empty
  lines, join lines, trim trailing whitespace, tabs ↔ spaces.
- **Search:** floating find/replace bar with case, whole-word and regex (with `$1`
  groups and `\n` / `\t` in the replacement), live match count, replace all as a
  single undo step.
- **Toolbar** under the menus in Notepad++'s order: New, Open, Save, Save All, Close,
  Close All · Cut, Copy, Paste · Undo, Redo · Find, Replace · Zoom, Word wrap, Show
  whitespace, Indent guides · Beautify. Hide it from View → Toolbar.
- **Beautify** (Edit menu, toolbar wand, Ctrl+Alt+Shift+B or Alt+Shift+F) for nearly
  every language. If a real formatter for the language is installed it is used (rustfmt,
  prettier, biome, black, ruff, clang-format, gofmt, shfmt, taplo, stylua, perltidy,
  dart format, zig fmt, nixfmt, mix format, ktlint, swift-format, pg_format, terraform
  fmt and ~25 more). Formatters that may run code from the project, and a project's own
  `node_modules/.bin`, are only used after you choose to trust that folder. Otherwise the
  built-in one runs:
  - JSON (keeps key order, number spelling and `//` comments), XML (elements with text
    stay as they are), CSS and SCSS: fully laid out.
  - C, C++, Objective-C, C#, Java, JavaScript, TypeScript, Rust, Go, Kotlin, Dart, Lua,
    GLSL, WGSL, Solidity and Protocol Buffers: re-indented by structure; no line is split
    or joined. A file with multi-line strings the built-in formatter cannot follow for
    certain is refused instead of risking a change to them.
  - Everything else (HTML, Less, Python, SQL, shell, Ruby, PHP, YAML, Markdown...): no re-indenting, only a
    clean-up of spaces at line ends and long runs of blank lines. Install the language's
    formatter for more.
  With a selection, only the selected lines are formatted, keeping their
  indentation (a selection that starts in the middle of a chain like `.map(...)` may move right).
  Built-in formatters only ever change whitespace (and, in CSS, add a missing
  final `;` or drop a doubled one), and they stop without touching the text if
  the result would differ in anything else.
- **Modern UI:** command palette (Ctrl+Shift+P) for every command and open tab,
  language picker, go to line, clickable status bar (encoding, EOL, indent, language,
  zoom), toasts, Ctrl+wheel zoom.
- **Fonts** come from fontconfig (`monospace`, `sans-serif`); CJK fonts load only when a
  file needs them.

## Shortcuts (Notepad++ compatible)

| | |
|---|---|
| Ctrl+N / O / S | New / Open / Save |
| Ctrl+Alt+S / Ctrl+Shift+S | Save As / Save All |
| Ctrl+W / Ctrl+Shift+T | Close tab / Reopen closed |
| Ctrl+Tab, Ctrl+PgUp/PgDn | Switch tabs |
| Ctrl+Z / Ctrl+Y | Undo / Redo |
| Ctrl+D | Duplicate line or selection |
| Ctrl+Shift+L | Delete line |
| Ctrl+Shift+↑/↓ or Alt+↑/↓ | Move line |
| Ctrl+Q or Ctrl+/ | Toggle comment |
| Ctrl+U / Ctrl+Shift+U | lowercase / UPPERCASE |
| Ctrl+J | Join lines |
| Ctrl+F / Ctrl+H | Find / Replace |
| F3 / Shift+F3 | Next / previous match |
| Ctrl+G | Go to line (`line` or `line:col`) |
| Ctrl+Shift+P | Command palette |
| Ctrl+Shift+G | Change language |
| Alt+Z | Word wrap |
| Ctrl+= / Ctrl+- / Ctrl+0 | Zoom |
| Ctrl+Alt+Shift+B or Alt+Shift+F | Beautify (selection or whole file) |
| Ctrl+E | Markdown: switch Plain text / Reading view |

## Settings

View → Open Settings File opens `~/.config/shirusu/settings.json` in a tab; saving it applies
it immediately.

Choose a formatter per language (the language names are the ones in the Language menu;
`{file}` becomes the file's path; `["builtin"]` always uses Shirusu's own):

```json
"formatters": {
  "Python": ["black", "-q", "-"],
  "JSON": ["builtin"]
}
```

## Development

```sh
cargo test                                    # unit + headless UI tests
SHIRUSU_SAMPLE=src/app.rs SHIRUSU_SHOTS=/tmp \
  cargo test screenshots -- --ignored         # render UI screenshots to PNG
SHIRUSU_DEBUG_FRAMES=1 shirusu                # print why and how long each frame ran
SHIRUSU_FMT_CORPUS=~/code:~/other \
  cargo test corpus -- --ignored --nocapture  # check the beautifiers on real files
```

## Not yet

Multiple cursors / column (Alt) selection, find in files, macros, split view, code
folding, minimap, printing, plugins.

## Credits

Inspired by [Notepad++](https://notepad-plus-plus.org/) and
[Notepad Next](https://github.com/dail8859/NotepadNext). Shirusu is an independent project: it is
not affiliated with either one and does not include their code. It is built on
[egui](https://github.com/emilk/egui), [syntect](https://github.com/trishume/syntect),
[two-face](https://github.com/CosmicHorrorDev/two-face),
[ropey](https://github.com/cessen/ropey),
[pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark),
[resvg](https://github.com/linebender/resvg),
[RaTeX](https://crates.io/crates/ratex-svg) (with the KaTeX fonts) and
[mermaid-rs-renderer](https://crates.io/crates/mermaid-rs-renderer).

## License

[MIT](LICENSE). Copyright 2026 MezaCode.
Libraries used by Shirusu keep their own licenses.
