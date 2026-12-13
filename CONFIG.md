# Configuration

## Opening a library

`yeda <library dir>` opens a specific library. Without one, yeda opens the current folder if it is a library, else the default library.

`yeda init` creates a library. In **Start**, choose an empty library or **import from Zotero**. Import brings over items, annotations, notes, tag colours and saved searches, and copies PDFs to the chosen place. Zotero can stay open; it is only read.

The wizard initializes git, pushes to **Git remote** if set, and writes `.stignore` if **Syncthing** is set to yes. After the library opens, choose whether to set up an LLM. Sign in with a subscription or enter an API key, then choose a default model. **Not now** or Esc skips LLM setup without closing the library. Run `:setup llm` to set it up later.

## The library

```
<library>/
  yeda.toml                               # settings shared by every device
  refs/<citekey>.toml                     # one reference each
  notes/<citekey>.md                      # your notes
  notes/<citekey>.ai.toml                 # what an LLM wrote for the tables
  annotations/<citekey>/<pdf>/annotations.toml  # annotations on one PDF
  annotations/<citekey>/<pdf>/critic_annotations.toml  # separate :critic review
  annotations/<citekey>/<pdf>/img/<id>.png      # image and ink annotations
```

PDF storage is outside the library folder: a local folder, a WebDAV folder or Dropbox, each holding `<citekey>/<file>`. Remote PDFs are cached locally. Add storage with `:setup storage`. A reference can have several `[[pdf]]` entries: `storage` names where the PDF is kept, and `id` names its annotations folder.

### Shared settings

`yeda.toml` holds shared settings such as PDF storage and saved searches:

```toml
[storage]
pdfs = { kind = "local", path = "~/yeda-pdfs" }
dav = { kind = "webdav", url = "https://dav.example.com/yeda/", user = "me" }
box = { kind = "dropbox", folder = "pdfs" }

[searches]
"To read" = { query = 'status:"^To Read$"', sort = "year", descending = true }
```

Each device can set its own folders under `[storage]`, in `~/.config/yeda/config.toml` on the desktop or `settings.toml` on Android.
On the desktop, set the top-level `default_key_scheme` to `"vim"` (the default) or `"non-vim"` in the same file. `yeda init` asks for this choice. Override TUI bindings separately under `[vim_keys.<context>]` and `[non_vim_keys.<context>]`; `:help` lists the contexts and examples. F12 or `:toggle-keys` switches the running TUI without changing the saved default.

## Fetching PDFs

Set `[fulltext] storage = "pdfs"` in `yeda.toml` to choose where fetched PDFs are saved.

`[fulltext.patterns]` in `yeda.toml` maps DOI prefixes to PDF URLs containing `{doi}`. These are tried before the built-in publisher URLs.

On Linux, the fetch window can sign in to a library proxy that omits an intermediate TLS certificate. It still rejects certificates that cannot be verified for the site.

## LLMs

LLM features use a profile from `yeda.toml`: a provider and a model. `:setup llm` opens Providers, Profiles and Defaults.

A provider is a preset (`anthropic`, `claude`, `codex`, `opencode-go`, `openrouter`) or set by hand. In `:setup llm providers`, choose `claude` for a Claude subscription or `codex` for a ChatGPT plan. Leave the key field empty and press Ctrl-S to sign in through your browser. Choose `anthropic` to use an Anthropic API key instead.

`:help providers` and [PROVIDERS.md](yeda-core/PROVIDERS.md) show each preset as config. To customize one, copy its table under a name of your own. A custom provider sets `protocol` (`chat-completions`, `responses` or `messages`), `base_url` and `auth` (`api-key`, `none` or `oauth` with a `sign_in` preset). It can also set `headers`, `user_agent` and `system_prefix`. Header and user-agent templates take `{app}`, `{version}`, `{repository}`, `{install}`, `{session}` (one per command), `{request}` and `{client_version}` (read from `client_version.url` at `client_version.pointer`).

A profile can set `documents` (`file`, or `text` for a model that takes no PDF), `structured_output` (`json-schema`, `json-object` or `prompt`), `reasoning_effort`, `max_output_tokens` and `body`. `:setup llm profiles` tests these by sending a one-page PDF and a schema, and says which option to change when the model cannot read it. Each command ends with the tokens it used, and the cost when the provider reports it.

```toml
[providers.claude]
preset = "anthropic"

[providers.lan]
protocol = "chat-completions"
base_url = "https://llm.lan/v1"
auth = "none"

[llm.claude]
provider = "claude"
model = "claude-opus-5-5"

[llm.local]
provider = "lan"
model = "qwen3"
documents = "text"

[llm_defaults]
default = "claude"
sync = "none"
```

In `:setup llm defaults`, `default` serves every feature. `discover`, `summarize`, `critic`, `do` and `sync` override it. With `sync` unset, `:sync` uses `default`. The selected provider receives the staged library diff and writes the commit message. With `sync = "none"`, no sync or global default, or a failed summary, the message uses `yeda sync` and file counts. The `yeda sync` CLI never sends the diff to an LLM.

A plan can only use `:add`, `:fetch`, `:summarize`, `:discover`, `:search`, `:cache`, `:extract`, `:cite`, `:table`, `:graph`, `:export`, `:save`, `:tag` and `:sync`. The request, the names of collections, tags, tables and PDF storage, and the titles of the marked (else selected) references go to the LLM server.

Search providers for `:discover` are set with `:setup web-search`.

## Secrets

Passwords and API keys live in the system secret store (`:secrets`), each tied to its server's address, so a key is only sent to the server it was entered for. Secrets only go to `https://` servers. Environment variables can replace or override the secret store (`:envvars`). A SearXNG instance behind basic auth takes its user name and password through `:setup web-search searxng`, in the secret store, never in the URL.

## Trust

`yeda.toml` is trusted like code: whoever can write to the library's git remote or Syncthing folder decides which servers get LLM requests, which proxies the fetch window uses and which WebDAV servers hold the PDFs. Dropbox storage can only point at Dropbox. They cannot get a secret: each is stored with its server's address, so a changed address finds none and yeda asks, naming the server.

PDF downloads go only over `https://` to public hosts (no `localhost`, `.local`, private or link-local addresses), through at most 5 redirects, and stop at 100 MB.
