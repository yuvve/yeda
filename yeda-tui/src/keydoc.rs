//! The key and command tables behind the `?` list and `KEYS.md`. `build.rs` includes this file,
//! so it uses nothing from the rest of the crate.

pub type Bindings = Vec<(String, String)>;

/// The actions keys are bound to, also run as `:<name>`.
pub const ACTIONS: &[(&str, &str)] = &[
    ("down", "move down"),
    ("up", "move up"),
    ("half-down", "move half a page down"),
    ("half-up", "move half a page up"),
    ("top", "go to the first entry"),
    ("bottom", "go to the last entry"),
    ("center", "scroll the reference list so the selected row is in the middle"),
    ("left", "focus the column to the left"),
    ("right", "focus the column to the right"),
    ("next-column", "focus the next column"),
    ("confirm", "end a range (keeping its marks), else focus the column to the right"),
    ("column", "show only the current column; again to show all"),
    ("wrap", "wrap long titles in the reference list, or cut them at the edge again"),
    ("search", "search; in the library column, filter it (:help explains the syntax)"),
    ("filter", "filter by field, with suggestions from the library"),
    ("sort", "sort"),
    ("clear", "cancel a range, else unmark all, else clear this column's search, else clear every search"),
    ("add", "add by DOI, arXiv ID or ISBN, into a collection and with tags you pick (Ctrl-S adds); a pasted list adds each"),
    ("open", "open the PDF in the reader (yeda read)"),
    ("edit", "edit the reference file in $EDITOR; on a saved search in the library column, its name, query and sort"),
    ("note", "edit the reference's note in $EDITOR"),
    ("duplicate", "a new reference filled in from the selected one, with its tags, collections and status; on a saved search in the library column, a new search; Ctrl-S saves"),
    ("mark", "mark or unmark the reference"),
    ("range", "mark a range as you move"),
    ("tags", "edit tags"),
    ("move", "move to a collection"),
    ("status-next", "next reading status"),
    ("status-prev", "previous reading status"),
    ("undo", "undo the last command's changes to the library"),
    ("redo", "redo what undo took back"),
    ("annotations", "show annotations"),
    ("extract", "extract the annotations embedded in the PDF"),
    ("tag-color", "colour the selected tag (library column)"),
    ("delete", "delete the reference or saved search"),
    ("command", "command line; Up/Down recall earlier commands, Tab/shift-Tab complete"),
    ("close-or-quit", "close the open table cell, table, graph or annotations, else quit"),
    ("graph-go", "finish marking a range, else go to the picked neighbour"),
    ("graph-back", "go back"),
    ("graph-tab", "next list under the graph: seeds, cites, cited by, top cited, top citing"),
    ("graph-tab-back", "previous list under the graph"),
    ("graph-sort", "sort the lists by global citations or by year"),
    ("graph-add", "add the picked paper, or the marked ones, by DOI"),
    ("graph-mark", "mark or unmark the picked paper, for a"),
    ("graph-range", "mark a range of papers as you move"),
    ("graph-escape", "cancel the current range, else close the graph"),
    ("graph-open", "open the picked paper's DOI in the browser"),
    ("neighbourhood", "show only the selected paper and its direct links"),
    ("graph-scroll-down", "scroll the graph down"),
    ("graph-scroll-up", "scroll the graph up"),
    ("open-annotation", "open the image in the viewer, or the entry in $EDITOR"),
    ("cluster-go", "select the picked paper or label"),
    ("cluster-back", "go back"),
    ("cluster-tab", "list the selected node's links, or every node"),
    ("table-left", "previous column of the table; from the first, the reference list"),
    ("table-right", "next column of the table"),
    ("table-hide", "hide the column"),
    ("table-show", "show the hidden columns again"),
    ("table-cell", "show the cell in full, or close it"),
    ("table-edit", "edit the cell in $EDITOR"),
    ("table-sort", "sort by the column; again reverses"),
    ("table-search", "show only rows with every word in some cell"),
    ("table-filter", "show only rows whose cell in this column matches (!x: doesn't; \"\": empty)"),
    ("table-clear", "close the cell, else clear the table's search and filters, else clear every search, else close the table"),
];

pub const COMMANDS: &[(&str, &str)] = &[
    (":add [--to <collection>] [--tag <tag>]… [DOI, arXiv ID or ISBN …]", "add these, or the ones typed in a prompt; you pick the collection, then the tags; with --to, into that collection without asking, and references already in the library join it too; --tag picks tags ahead (with --to, without asking); tags also go on references already in the library"),
    (":do [--llm <profile>] <request>", "have the LLM turn a request into commands, such as add, fetch and summarize; you approve the plan before it runs, and undo takes it all back"),
    (":search <query>", "show only the references the query matches, in the library column; the same as typing it after the search key"),
    (":save <name>", "save the current search"),
    (":tag <tag> …", "add these tags to the selected or marked references; quote a tag with spaces"),
    (":summarize[!] [table] [--llm <profile>]", "fill the reference's table row with an LLM; ! overwrites"),
    (":critic [--llm <profile>]", "have the LLM review the selected paper critically, with the marked ones as context: its claims, conclusions, filler, errors and references, checked in OpenAlex; the reader shows the result as annotations, zc (Alt-V c) hides them; again replaces them"),
    (":cancel", "stop summarizing after the current paper"),
    (":export <table> <file.csv>", "export a table"),
    (":attach <file.pdf> [storage]", "add a PDF, copying or uploading it to a storage"),
    (":new", "add a reference by hand, into the selected collection, with the tags you type; Ctrl-S saves"),
    (":cache", "download the selected or marked references' remote PDFs that are missing here or changed on the server"),
    (":storage migrate <storage>", "copy the PDFs in the default storage there, keeping their annotations, then make it the default; the originals stay"),
    (":detach", "remove one of the selected reference's PDFs with its annotations; the file stays where it is"),
    (":sync", "commit, pull and push the library with git"),
    (":diff", "the library's changes since the last :sync; v (Space) marks, d d (Delete) undoes the selected or marked files"),
    (":git-init [url]", "make the library folder a git repository and commit it; with a URL, push it there as origin"),
    (":graph[!] [citations]", "citation graph of the selected or marked references, from OpenAlex (:help explains it)"),
    (":graph tags", "the selected or marked references and their tags, clustered"),
    (":graph col <column>", "the same with a table column's values, such as :graph col group"),
    (":discover[!] [--like] [--llm <profile>] [what]", "ask the LLM for papers like the marked ones (--like), or as described, searching the web and arXiv; with neither it opens a form; ! skips cached results"),
    (":found", "the papers the last :discover found"),
    (":history", "past commands; Enter puts one on the command line (Ctrl-R there)"),
    (":setup", "list everything :setup sets, as it is set now; Enter changes one"),
    (":setup llm providers|profiles, :setup storage|table", "Enter edits, Ctrl-A adds, dd (Delete) deletes, / (Ctrl-F) filters; * (Alt-D) in storage sets the default"),
    (":setup openalex", "set the optional OpenAlex API key, testing it first"),
    (":setup web-search", "the search providers :discover uses; Enter changes a row, e (F2) sets a key/URL"),
    (":setup proxy", "set the library proxies :fetch opens papers through"),
    (":setup llm defaults", "the profile every LLM feature uses, one per feature, and :sync's summary or none"),
    (":config [library|device]", "edit yeda.toml, or this device's config.toml, in $EDITOR"),
    (":secrets", "every password, API key and OAuth token the config uses: where each is set; set, replace or remove them"),
    (":envvars", "the environment variable that sets each secret, and which ones need an alias to tell them apart"),
    (":graph close", "close the graph shown"),
    (":table [name]", "a table of the selected or marked references; without a name, pick one (:help explains it)"),
    (":table close", "close the table"),
    (":table rename <old> <new>", "rename a table in yeda.toml and in every paper's LLM file"),
    (":cite [format]", "copy the selected or marked references: bibtex, ident (DOI, arXiv ID, ISBN or URL), a style (ieee, apa, …) or a .csl file"),
    (":fetch [storage]", "find and attach PDFs for the selected or marked references (:help explains it)"),
    (":keys", "this list"),
    (":toggle-keys", "switch between vim and non-vim keys for this session without changing the saved default"),
    (":help", "guide: search syntax (AND, OR, NOT, fields), filters, saved searches"),
    (":help providers", "every provider preset as config, to pick or copy into yeda.toml"),
    (":failed", "what the last add or fetch could not get, with the reasons"),
    (":log", "every typed command, status message and failure, with times, in $EDITOR"),
    (":q", "quit"),
    (":<action>", "any action above, such as :annotations"),
];

/// Editing keys of the command line and every other text box; fixed, not in the keymap.
pub const TEXT_KEYS: &[(&str, &str)] = &[
    ("Left Right Home End", "move the cursor (Ctrl-A Ctrl-E: start / end)"),
    ("Backspace Delete", "delete before / at the cursor"),
    ("Ctrl-W Ctrl-Backspace", "delete the word before the cursor"),
    ("Ctrl-U", "delete everything before the cursor"),
    ("Ctrl-G", "edit text in $EDITOR (never a masked field; on the command line also Ctrl-X Ctrl-E)"),
    ("Tab Shift-Tab", "in the command line and other text boxes: complete the last word"),
    ("Up Down", "on the command line: earlier / later commands"),
    ("Ctrl-R", "on the command line: past commands containing what is typed (:history)"),
];

pub const MODAL_KEYS: &[(&str, &str)] = &[
    ("j / Down, k / Up", "browse next / previous row, wrapping"),
    ("Ctrl-D / Ctrl-U, PageDown / PageUp", "browse half a page down / up, clamped"),
    ("g / Home, G / End", "browse first / last row"),
    ("Enter / a, i", "open a form field at the end, or at the start with i; act on a list item"),
    ("Ctrl-A (browse)", "add where available"),
    ("dd / Delete (browse)", "clear a field or remove an item; confirm stored entries and secrets with y"),
    ("/, Ctrl-F (browse)", "type a list filter; Enter keeps it, Esc clears it"),
    ("Ctrl-S (browse)", "save or apply the form"),
    ("Esc / q (browse)", "close without saving; clear a list filter first"),
    ("Esc (init LLM setup)", "skip LLM setup and leave the library open; inside a field, undo the edit first"),
    ("Tab / Shift-Tab (browse)", "no action; other letters and digits do not edit a field"),
];

pub const MODAL_KEYS_NON_VIM: &[(&str, &str)] = &[
    ("Down, Up", "browse next / previous row, wrapping"),
    ("PageDown / PageUp, Ctrl-D / Ctrl-U", "browse half a page down / up, clamped"),
    ("Home, End", "browse first / last row"),
    ("Enter", "open a form field at the end, or act on a list item"),
    ("Ctrl-A (browse)", "add where available"),
    ("Delete (browse)", "clear a field or remove an item; confirm stored entries and secrets with Enter"),
    ("Ctrl-F (browse)", "type a list filter; Enter keeps it, Esc clears it"),
    ("Ctrl-S (browse)", "save or apply the form"),
    ("Esc (browse)", "close without saving; clear a list filter first"),
    ("Esc (init LLM setup)", "skip LLM setup and leave the library open; inside a field, undo the edit first"),
    ("Tab / Shift-Tab (browse)", "no action; letters and digits do not edit a field"),
    ("Space (:found, :diff)", "mark a row"),
    ("Ctrl-O (:found)", "open the DOI"),
    ("Delete (:diff)", "undo the selected or marked files"),
    ("F2 (:setup web-search)", "set a key or URL"),
    ("Alt-D (:setup storage)", "make it the default"),
    ("F5 (:discover form)", "search without cached results"),
    ("Ctrl-F, F3 / F4 (help)", "search, next / previous match"),
    ("Enter (questions)", "confirm; any other key cancels"),
];

const MODAL_EDIT_KEYS: &[(&str, &str)] = &[
    ("typing (edit)", "edit text and fuzzy-filter the field's options"),
    ("Up / Down, Ctrl-P / Ctrl-N (edit)", "move the highlight; Up from the first match goes back to the typed text (free-text fields)"),
    ("Ctrl-D / Ctrl-U, PageDown / PageUp (edit)", "move the highlight half a page while options are shown"),
    ("Tab (edit)", "complete the box: the highlighted option, else words, field values or colors it can hold; Tab again cycles, Shift-Tab goes back"),
    ("Tab (folder field)", "open the highlighted folder to browse inside it; ../ goes up"),
    ("Enter (edit)", "take the highlighted option, or keep the typed text; an option-only field stays open without a match"),
    ("Ctrl-S (edit)", "keep the edit and save or apply the form"),
    ("Esc (edit)", "drop the edit and keep the old value"),
];

pub const NOTES: &[(&str, &str)] = &[
    ("¶", "before a title in the list: a text: term found its words in the paper's PDF text"),
    ("mouse", "a click selects and focuses; the wheel moves the selection, or scrolls the graph"),
    ("narrow", "below 120 columns the right column is hidden, below 80 the library column too"),
    ("--name value", "an option, anywhere in a command (also --name=value; put a value with spaces in \"double quotes\"); -- ends options, so the rest is text"),
    ("keys", "default_key_scheme in ~/.config/yeda/config.toml picks the startup scheme; override bindings under [vim_keys.<context>] or [non_vim_keys.<context>] (:help shows how)"),
];

/// The description of a bound command line, from the action or command it names.
pub fn describe(command: &str) -> String {
    let name = command.split_whitespace().next().unwrap_or_default();
    let found = ACTIONS.iter().find(|(a, _)| *a == name).map(|(_, d)| *d);
    let found = found.or_else(|| COMMANDS.iter().find(|(c, _)| c.trim_start_matches(':').split([' ', '[', '!']).next() == Some(name)).map(|(_, d)| *d));
    found.map_or_else(|| format!(":{command}"), |d| if command.contains(' ') { format!("{d} (:{command})") } else { d.to_string() })
}

/// The keymap grouped by command per context, then the fixed keys and the commands. A heading
/// row has a key starting with `[`; a blank row separates sections. `contexts` holds each
/// context's bindings as (keys, command line) in definition order.
pub fn rows(contexts: &[(&str, Bindings)], modal: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    for (context, bindings) in contexts {
        let mut grouped: Vec<(&str, Vec<&str>)> = Vec::new();
        for (keys, command) in bindings {
            match grouped.iter_mut().find(|(c, _)| c == command) {
                Some((_, all)) => all.push(keys),
                None => grouped.push((command, vec![keys])),
            }
        }
        if grouped.is_empty() {
            continue;
        }
        rows.push((String::new(), String::new()));
        rows.push((format!("[{context}]"), if *context == "normal" { "everywhere".into() } else { format!("in the {context} column") }));
        rows.extend(grouped.into_iter().map(|(command, keys)| (keys.join(" "), describe(command))));
    }
    rows.push((String::new(), String::new()));
    rows.push(("[text boxes]".into(), "the command line, searches, forms and pickers".into()));
    rows.extend(TEXT_KEYS.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    rows.push((String::new(), String::new()));
    rows.push(("[modals]".into(), "browse or edit in forms and pickers".into()));
    rows.extend(modal.iter().chain(MODAL_EDIT_KEYS).map(|(k, v)| (k.to_string(), v.to_string())));
    rows.push((String::new(), String::new()));
    rows.extend(COMMANDS.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    rows.push(("yeda completions <bash|zsh|fish>".into(), "set up Tab completion in your shell; see Shell completion in :help".into()));
    rows.extend(NOTES.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    rows.remove(0);
    rows
}

/// `rows` as Markdown: a table per section.
#[allow(dead_code)] // only `build.rs` calls it
pub fn markdown(title: &str, rows: &[(String, String)]) -> String {
    let mut out = format!("# {title}\n\nGenerated from the built-in key bindings; do not edit.\n");
    let mut open = false;
    for (key, text) in rows {
        if key.is_empty() && text.is_empty() {
            open = false;
        } else if key.starts_with('[') {
            out += &format!("\n## {}\n\n{text}\n", key.trim_matches(['[', ']']));
            out += "\n| Keys | Does |\n| --- | --- |\n";
            open = true;
        } else {
            if !open {
                out += "\n## Commands\n\n| | |\n| --- | --- |\n";
                open = true;
            }
            out += &format!("| `{}` | {} |\n", key.replace('|', "\\|"), text.replace('|', "\\|"));
        }
    }
    out
}
