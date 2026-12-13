# yeda-reader

Part of [yeda](https://github.com/yuvve/yeda), and not meant to be used on its own: install yeda with `cargo install yeda`, which runs this reader as `yeda read`.

A desktop PDF reader and annotator with vim or non-vim keys, built on Tauri v2 and a fork of [zotero/reader](https://github.com/zotero/reader). The fork is a submodule at `reader/`.

```sh
yeda read <file.pdf> [--annotations <dir>] [--page N] [--keys vim|non-vim]
```

Annotations are stored in `<dir>/annotations.toml`, merged by `id`. Image and ink annotations also get a PNG in `<dir>/img/`. Without `--annotations`, the folder is `<file.pdf>.annotations/`. yeda-tui passes the PDF's `annotations/<citekey>/<pdf id>` of the library.

With vim keys, use `v` for caret and visual selection, the `t` tool menu (`th` highlight, `tu` underline, `tn` note) to annotate, `[` and `]` to move between annotations, and `(` and `)` between sections. A hint menu lists what follows `d`, `g`, `z`, `t` and `C`. `yeda read --keys non-vim` selects non-vim keys explicitly. Without `--keys`, standalone launches use `default_key_scheme` from the device config; launches from the TUI use its active scheme. See [reader keys](KEYS.md) for both schemes.

![Selecting PDF text with the keyboard in visual mode](screenshots/visual-selection.png)

![The hint menu after pressing t](screenshots/key-hints.png)

## Building

```sh
cargo run -p yeda-reader -- <file.pdf>
```

The build runs npm to build the web frontend, so it needs Node.js. yeda links this crate: `yeda read` is the same reader, and its keys are listed in yeda's `:help`. It also holds the browser window behind yeda's `:fetch`.
