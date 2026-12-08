# Reader keys

Generated from `src/vim.ts`; do not edit.

| Vim | Non-vim | Does |
| --- | --- | --- |
| `v` | `F7` | Caret mode; again: select from the caret (visual); again: back to the caret |
| `h` | `ArrowLeft` | Caret: previous character |
| `l` | `ArrowRight` | Caret: next character |
| `j` | `ArrowDown` | Scroll down; caret: next line |
| `k` | `ArrowUp` | Scroll up; caret: previous line |
| `w` | `Ctrl-ArrowRight` | Caret: next word |
| `b` | `Ctrl-ArrowLeft` | Caret: word start |
| `e` |  | Caret: word end |
| `0` | `Home` | Caret: line start |
| `$` | `End` | Caret: line end |
| `zz` | `Alt-V z` | Caret: center the view on it |
| `za` | `Alt-V a` | Hide or show your annotations |
| `zc` | `Alt-V c` | Hide or show the critic's annotations (:critic in yeda) |
| `zA` | `Alt-V A` | Show or hide the annotations sidebar |
| `zO` | `Alt-V O` | Show or hide the outline sidebar |
| `zC` | `Alt-V C` | Column mode |
| `Ctrl-d` |  | Scroll half a page down |
| `Ctrl-u` |  | Scroll half a page up |
| `J` | `Alt-ArrowDown` | Next page |
| `K` | `Alt-ArrowUp` | Previous page |
| `Space / Shift-Space` | `Space / Shift-Space` | Next / previous page |
| `gg` | `Ctrl-Home` | First page |
| `G` | `Ctrl-End` | Last page |
| `NG` |  | Go to page N |
| `/` | `Ctrl-F` | Search |
| `n` | `F3` | Next search result; caret: move there |
| `N` | `Shift-F3` | Previous search result; caret: move there |
| `+` | `Ctrl-= / Ctrl-+` | Zoom in |
| `-` | `Ctrl--` | Zoom out |
| `=` | `Ctrl-0` | Reset zoom |
| `o` | `Tab` | Visual: other end of the selection; area: other corner |
| `go` | `Alt-G o` | Jump to a section |
| `ga` | `Alt-G a` | Jump to an annotation |
| `th` | `Alt-T h` | Highlight tool; with a selection, highlight it |
| `tu` | `Alt-T u` | Underline tool; with a selection, underline it |
| `tn` | `Alt-T n` | Note tool; in caret mode, place a note at the caret |
| `tx` | `Alt-T x` | Text tool; in caret mode, place a text box at the caret |
| `ta` | `Alt-T a` | Image area tool; draws one from the keyboard, starting at the caret in caret mode |
| `tk` | `Alt-T k` | Ink tool (mouse or pen) |
| `te` | `Alt-T e` | Eraser tool (mouse or pen) |
| `tp` | `Alt-T p` | Back to selection |
| `Cy` | `Alt-C y` | Colour yellow for the selected annotations, else for the tools |
| `Cr` | `Alt-C r` | Colour red |
| `Cg` | `Alt-C g` | Colour green |
| `Cb` | `Alt-C b` | Colour blue |
| `Cp` | `Alt-C p` | Colour purple |
| `Cm` | `Alt-C m` | Colour magenta |
| `Co` | `Alt-C o` | Colour orange |
| `Cx` | `Alt-C x` | Colour gray |
| `Enter` | `Enter` | Area: save the image annotation |
| `Escape` | `Escape` | Leave area, visual or caret mode, else back to selection |
| `]` | `F8` | Select the next annotation |
| `[` | `Shift-F8` | Select the previous annotation |
| `)` | `F6` | Jump to the next section |
| `(` | `Shift-F6` | Jump to the previous section |
| `dd` | `Delete` | Delete the selected annotation |
| `c` | `F2` | Edit the selected annotation's comment |
| `T` | `Ctrl-T` | Edit the selected annotation's tags |
| `y` | `Ctrl-C` | Copy the selected text |
| `?` | `F1` | Show this help |
| `q` | `Ctrl-Q` | Close the reader |
