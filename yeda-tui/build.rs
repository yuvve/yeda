#[path = "src/keydoc.rs"]
mod keydoc;

const CONTEXTS: [&str; 6] = ["normal", "library", "graph", "cluster", "table", "annotations"];

fn main() {
    println!("cargo:rerun-if-changed=src/keydoc.rs");
    println!("cargo:rerun-if-changed=src/keys.toml");
    println!("cargo:rerun-if-changed=src/keys-non-vim.toml");
    write_keys(
        "KEYS.md",
        "Keys and commands",
        include_str!("src/keys.toml"),
        keydoc::MODAL_KEYS,
    );
    write_keys(
        "KEYS-non-vim.md",
        "Non-vim keys and commands",
        include_str!("src/keys-non-vim.toml"),
        keydoc::MODAL_KEYS_NON_VIM,
    );
}

fn write_keys(path: &str, title: &str, bindings: &str, modal: &[(&str, &str)]) {
    let defaults: toml::Table = toml::from_str(bindings).expect("built-in key bindings");
    let text = keydoc::markdown(title, &keydoc::rows(&contexts(&defaults), modal));
    if std::fs::read_to_string(path).ok().as_deref() != Some(&text) {
        std::fs::write(path, text).unwrap_or_else(|err| panic!("write {path}: {err}"));
    }
}

fn contexts(defaults: &toml::Table) -> Vec<(&'static str, keydoc::Bindings)> {
    let keys = defaults["keys"].as_table().expect("[keys]");
    CONTEXTS
        .iter()
        .map(|context| {
            let bindings = keys.get(*context).and_then(|t| t.as_table()).into_iter().flatten();
            (*context, bindings.map(|(k, c)| (k.split_whitespace().collect(), c.as_str().expect("command").to_string())).collect())
        })
        .collect()
}
