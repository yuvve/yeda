# Keys and commands

Generated from the built-in key bindings; do not edit.

## normal

everywhere

| Keys | Does |
| --- | --- |
| `j Down` | move down |
| `k Up` | move up |
| `ctrl-d` | move half a page down |
| `ctrl-u` | move half a page up |
| `gg` | go to the first entry |
| `G` | go to the last entry |
| `zz` | scroll the reference list so the selected row is in the middle |
| `h Left` | focus the column to the left |
| `l Right` | focus the column to the right |
| `Enter` | end a range (keeping its marks), else focus the column to the right |
| `Tab` | focus the next column |
| `c` | show only the current column; again to show all |
| `w` | wrap long titles in the reference list, or cut them at the edge again |
| `/` | search; in the library column, filter it (:help explains the syntax) |
| `f` | filter by field, with suggestions from the library |
| `s` | sort |
| `Esc` | cancel a range, else unmark all, else clear this column's search, else clear every search |
| `a` | add by DOI, arXiv ID or ISBN, into a collection and with tags you pick (Ctrl-S adds); a pasted list adds each |
| `o` | open the PDF in the reader (yeda read) |
| `e` | edit the reference file in $EDITOR; on a saved search in the library column, its name, query and sort |
| `n` | edit the reference's note in $EDITOR |
| `v` | mark or unmark the reference |
| `V` | mark a range as you move |
| `t` | edit tags |
| `m` | move to a collection |
| `r` | next reading status |
| `R` | previous reading status |
| `u` | undo the last command's changes to the library |
| `ctrl-r` | redo what undo took back |
| `A` | show annotations |
| `T` | a table of the selected or marked references; without a name, pick one (:help explains it) |
| `x` | extract the annotations embedded in the PDF |
| `C` | colour the selected tag (library column) |
| `dd` | delete the reference or saved search |
| `yy` | a new reference filled in from the selected one, with its tags, collections and status; on a saved search in the library column, a new search; Ctrl-S saves |
| `:` | command line; Up/Down recall earlier commands, Tab/shift-Tab complete |
| `?` | this list |
| `F12` | switch between vim and non-vim keys for this session without changing the saved default |
| `q` | close the open table cell, table, graph or annotations, else quit |
| `ctrl-e` | scroll the graph down |
| `ctrl-y` | scroll the graph up |

## graph

in the graph column

| Keys | Does |
| --- | --- |
| `Enter` | finish marking a range, else go to the picked neighbour |
| `Backspace` | go back |
| `Tab` | next list under the graph: seeds, cites, cited by, top cited, top citing |
| `shift-Tab` | previous list under the graph |
| `s` | sort the lists by global citations or by year |
| `N` | show only the selected paper and its direct links |
| `a` | add the picked paper, or the marked ones, by DOI |
| `v` | mark or unmark the picked paper, for a |
| `V` | mark a range of papers as you move |
| `o` | open the picked paper's DOI in the browser |
| `Esc` | cancel the current range, else close the graph |

## cluster

in the cluster column

| Keys | Does |
| --- | --- |
| `Enter` | select the picked paper or label |
| `Backspace` | go back |
| `Tab shift-Tab` | list the selected node's links, or every node |
| `Esc` | citation graph of the selected or marked references, from OpenAlex (:help explains it) (:graph close) |

## table

in the table column

| Keys | Does |
| --- | --- |
| `h Left` | previous column of the table; from the first, the reference list |
| `l Right` | next column of the table |
| `-` | hide the column |
| `+` | show the hidden columns again |
| `Enter` | show the cell in full, or close it |
| `e` | edit the cell in $EDITOR |
| `s` | sort by the column; again reverses |
| `/` | show only rows with every word in some cell |
| `f` | show only rows whose cell in this column matches (!x: doesn't; "": empty) |
| `Esc` | close the cell, else clear the table's search and filters, else clear every search, else close the table |

## annotations

in the annotations column

| Keys | Does |
| --- | --- |
| `o` | open the image in the viewer, or the entry in $EDITOR |

## text boxes

the command line, searches, forms and pickers

| Keys | Does |
| --- | --- |
| `Left Right Home End` | move the cursor (Ctrl-A Ctrl-E: start / end) |
| `Backspace Delete` | delete before / at the cursor |
| `Ctrl-W Ctrl-Backspace` | delete the word before the cursor |
| `Ctrl-U` | delete everything before the cursor |
| `Ctrl-G` | edit text in $EDITOR (never a masked field; on the command line also Ctrl-X Ctrl-E) |
| `Tab Shift-Tab` | in the command line and other text boxes: complete the last word |
| `Up Down` | on the command line: earlier / later commands |
| `Ctrl-R` | on the command line: past commands containing what is typed (:history) |

## modals

browse or edit in forms and pickers

| Keys | Does |
| --- | --- |
| `j / Down, k / Up` | browse next / previous row, wrapping |
| `Ctrl-D / Ctrl-U, PageDown / PageUp` | browse half a page down / up, clamped |
| `g / Home, G / End` | browse first / last row |
| `Enter / a, i` | open a form field at the end, or at the start with i; act on a list item |
| `Ctrl-A (browse)` | add where available |
| `dd / Delete (browse)` | clear a field or remove an item; confirm stored entries and secrets with y |
| `/, Ctrl-F (browse)` | type a list filter; Enter keeps it, Esc clears it |
| `Ctrl-S (browse)` | save or apply the form |
| `Esc / q (browse)` | close without saving; clear a list filter first |
| `Esc (init LLM setup)` | skip LLM setup and leave the library open; inside a field, undo the edit first |
| `Tab / Shift-Tab (browse)` | no action; other letters and digits do not edit a field |
| `typing (edit)` | edit text and fuzzy-filter the field's options |
| `Up / Down, Ctrl-P / Ctrl-N (edit)` | move the highlight; Up from the first match goes back to the typed text (free-text fields) |
| `Ctrl-D / Ctrl-U, PageDown / PageUp (edit)` | move the highlight half a page while options are shown |
| `Tab (edit)` | complete the box: the highlighted option, else words, field values or colors it can hold; Tab again cycles, Shift-Tab goes back |
| `Tab (folder field)` | open the highlighted folder to browse inside it; ../ goes up |
| `Enter (edit)` | take the highlighted option, or keep the typed text; an option-only field stays open without a match |
| `Ctrl-S (edit)` | keep the edit and save or apply the form |
| `Esc (edit)` | drop the edit and keep the old value |

## Commands

| | |
| --- | --- |
| `:add [--to <collection>] [--tag <tag>]… [DOI, arXiv ID or ISBN …]` | add these, or the ones typed in a prompt; you pick the collection, then the tags; with --to, into that collection without asking, and references already in the library join it too; --tag picks tags ahead (with --to, without asking); tags also go on references already in the library |
| `:do [--llm <profile>] <request>` | have the LLM turn a request into commands, such as add, fetch and summarize; you approve the plan before it runs, and undo takes it all back |
| `:search <query>` | show only the references the query matches, in the library column; the same as typing it after the search key |
| `:save <name>` | save the current search |
| `:tag <tag> …` | add these tags to the selected or marked references; quote a tag with spaces |
| `:summarize[!] [table] [--llm <profile>]` | fill the reference's table row with an LLM; ! overwrites |
| `:critic [--llm <profile>]` | have the LLM review the selected paper critically, with the marked ones as context: its claims, conclusions, filler, errors and references, checked in OpenAlex; the reader shows the result as annotations, zc (Alt-V c) hides them; again replaces them |
| `:cancel` | stop summarizing after the current paper |
| `:export <table> <file.csv>` | export a table |
| `:attach <file.pdf> [storage]` | add a PDF, copying or uploading it to a storage |
| `:new` | add a reference by hand, into the selected collection, with the tags you type; Ctrl-S saves |
| `:cache` | download the selected or marked references' remote PDFs that are missing here or changed on the server |
| `:storage migrate <storage>` | copy the PDFs in the default storage there, keeping their annotations, then make it the default; the originals stay |
| `:detach` | remove one of the selected reference's PDFs with its annotations; the file stays where it is |
| `:sync` | commit, pull and push the library with git |
| `:diff` | the library's changes since the last :sync; v (Space) marks, d d (Delete) undoes the selected or marked files |
| `:git-init [url]` | make the library folder a git repository and commit it; with a URL, push it there as origin |
| `:graph[!] [citations]` | citation graph of the selected or marked references, from OpenAlex (:help explains it) |
| `:graph tags` | the selected or marked references and their tags, clustered |
| `:graph col <column>` | the same with a table column's values, such as :graph col group |
| `:discover[!] [--like] [--llm <profile>] [what]` | ask the LLM for papers like the marked ones (--like), or as described, searching the web and arXiv; with neither it opens a form; ! skips cached results |
| `:found` | the papers the last :discover found |
| `:history` | past commands; Enter puts one on the command line (Ctrl-R there) |
| `:setup` | list everything :setup sets, as it is set now; Enter changes one |
| `:setup llm providers\|profiles, :setup storage\|table` | Enter edits, Ctrl-A adds, dd (Delete) deletes, / (Ctrl-F) filters; * (Alt-D) in storage sets the default |
| `:setup openalex` | set the optional OpenAlex API key, testing it first |
| `:setup web-search` | the search providers :discover uses; Enter changes a row, e (F2) sets a key/URL |
| `:setup proxy` | set the library proxies :fetch opens papers through |
| `:setup llm defaults` | the profile every LLM feature uses, one per feature, and :sync's summary or none |
| `:config [library\|device]` | edit yeda.toml, or this device's config.toml, in $EDITOR |
| `:secrets` | every password, API key and OAuth token the config uses: where each is set; set, replace or remove them |
| `:envvars` | the environment variable that sets each secret, and which ones need an alias to tell them apart |
| `:graph close` | close the graph shown |
| `:table [name]` | a table of the selected or marked references; without a name, pick one (:help explains it) |
| `:table close` | close the table |
| `:table rename <old> <new>` | rename a table in yeda.toml and in every paper's LLM file |
| `:cite [format]` | copy the selected or marked references: bibtex, ident (DOI, arXiv ID, ISBN or URL), a style (ieee, apa, …) or a .csl file |
| `:fetch [storage]` | find and attach PDFs for the selected or marked references (:help explains it) |
| `:keys` | this list |
| `:toggle-keys` | switch between vim and non-vim keys for this session without changing the saved default |
| `:help` | guide: search syntax (AND, OR, NOT, fields), filters, saved searches |
| `:help providers` | every provider preset as config, to pick or copy into yeda.toml |
| `:failed` | what the last add or fetch could not get, with the reasons |
| `:log` | every typed command, status message and failure, with times, in $EDITOR |
| `:q` | quit |
| `:<action>` | any action above, such as :annotations |
| `yeda completions <bash\|zsh\|fish>` | set up Tab completion in your shell; see Shell completion in :help |
| `¶` | before a title in the list: a text: term found its words in the paper's PDF text |
| `mouse` | a click selects and focuses; the wheel moves the selection, or scrolls the graph |
| `narrow` | below 120 columns the right column is hidden, below 80 the library column too |
| `--name value` | an option, anywhere in a command (also --name=value; put a value with spaces in "double quotes"); -- ends options, so the rest is text |
| `keys` | default_key_scheme in ~/.config/yeda/config.toml picks the startup scheme; override bindings under [vim_keys.<context>] or [non_vim_keys.<context>] (:help shows how) |
