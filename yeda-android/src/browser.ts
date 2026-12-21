import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import { hasFileAccess, pickFolder, pickPdf, requestFileAccess, signInDropbox } from './bridge';
import { einkMode, setEinkMode } from '../../yeda-reader/src/pen';
import { inspect, Region } from './pdftext';

type Filter =
	| { kind: 'all' }
	| { kind: 'search'; value: [string, string] }
	| { kind: 'collection'; value: string }
	| { kind: 'tag'; value: string };

interface Overview {
	sidebar: { filter: Filter; color: string | null; sort: Sort | null }[];
	statuses: string[];
	filter_fields: [string, string][];
	sort_fields: [string, string][];
	storage: string[];
	git: string | null;
}

interface Sort {
	field: string;
	descending: boolean;
}

interface Row {
	key: string;
	title: string;
	authors: string[];
	year: number | null;
	status: string;
	tags: string[];
	has_pdf: boolean;
}

interface Annotation {
	/** The id of the PDF it is on. */
	pdf: string;
	id: string;
	kind: string;
	page: string;
	color?: string;
	text?: string;
	comment?: string;
	image?: string;
}

interface Ref {
	type: string;
	title: string;
	authors: string[];
	year?: number;
	doi?: string;
	tags: string[];
	collections: string[];
	status: string;
	pdf?: Pdf[];
	extra?: Record<string, unknown>;
}

interface Pdf {
	id: string;
	storage: string;
	path: string;
}

interface Details {
	key: string;
	ref: Ref;
	raw: string;
	note: string;
	annotations: Annotation[];
}

type OpenRef =
	| { status: 'opened' }
	| { status: 'missingStorage'; storage: string }
	| { status: 'needsPassword'; account: string; label: string; rejected: boolean }
	| { status: 'needsSignIn'; storage: string; label: string }
	| { status: 'synced'; message: string };

interface StorageRow {
	name: string;
	kind: 'local' | 'webdav' | 'dropbox';
	label: string;
	pdfs: number;
	state: 'ready' | 'needsFolder' | 'needsPassword' | 'needsSignIn';
}

const STORAGE_STATE: Record<StorageRow['state'], string> = {
	ready: '✓ connected', needsFolder: 'folder not chosen', needsPassword: 'password needed', needsSignIn: 'not signed in',
};

const STYLE = `
.yeda { position: fixed; inset: 0; z-index: 10000; display: flex; flex-direction: column; background: #fff; color: #000;
	font: 18px sans-serif; }
.yeda * { box-sizing: border-box; transition: none !important; animation: none !important; }
.yeda button, .yeda input, .yeda select, .yeda textarea { font: inherit; padding: 10px 14px; border: 2px solid #000;
	background: #fff; color: #000; border-radius: 0; }
.yeda .bar:not([hidden]) { display: flex; gap: 8px; padding: 8px; border-bottom: 2px solid #000; align-items: center; flex-wrap: wrap; }
.yeda .bar input { flex: 1; min-width: 8em; }
.yeda main { flex: 1; overflow: auto; padding: 8px; }
.yeda .status { padding: 8px; border-top: 2px solid #000; min-height: 1.5em; font-size: 14px; overflow-wrap: anywhere; }
.yeda .status:empty { display: none; }
.yeda ul { list-style: none; margin: 0; padding: 0; }
.yeda li { padding: 12px 4px; border-bottom: 1px solid #000; }
.yeda .references li:nth-child(even) { background: #dcdcdc; }
.yeda .meta { font-size: 14px; margin-top: 4px; }
.yeda .chip { display: inline-block; border: 1px solid #000; padding: 2px 8px; margin: 2px 4px 2px 0; font-size: 14px; }
.yeda .chip button { border: none; padding: 0 0 0 8px; background: none; color: inherit; }
.yeda .actions { display: flex; flex-wrap: wrap; gap: 8px; margin: 12px 0; }
.yeda table { border-collapse: collapse; width: 100%; font-size: 15px; }
.yeda td { border-bottom: 1px solid #000; padding: 6px 4px; vertical-align: top; overflow-wrap: anywhere; }
.yeda td:first-child { font-weight: bold; width: 30%; }
.yeda textarea { width: 100%; height: 60vh; }
.yeda textarea.mono { font-family: monospace; font-size: 15px; }
.yeda .annotation { border-left: 8px solid #000; padding-left: 8px; }
.yeda .annotation img { max-width: 100%; border: 1px solid #000; }
.yeda .dim { opacity: 0.5; }
.yeda h2 { font-size: 20px; margin: 8px 0; }
.yeda .suggest { position: relative; display: inline-block; }
.yeda .suggestions { position: absolute; left: 0; right: 0; top: 100%; z-index: 1; background: #fff;
	border: 2px solid #000; border-top: none; max-height: 40vh; overflow: auto; }
.yeda .suggestions li { padding: 10px 14px; }
`;

const GLYPHS: Record<string, string> = { 'New': '✦', 'To Read': '○', 'In Progress': '◐', 'Read': '●', 'Not Reading': '✕' };

type Child = Node | string | null | undefined | false;

function h<K extends keyof HTMLElementTagNameMap>(tag: K, props: Record<string, unknown> = {}, ...children: Child[]) {
	const e = document.createElement(tag);
	Object.assign(e, props);
	e.append(...children.filter((c): c is Node | string => !!c));
	return e;
}

const button = (text: string, onclick: () => unknown) => h('button', { onclick }, text);

function filterLabel(f: Filter): string {
	switch (f.kind) {
		case 'all': return 'All';
		case 'search': return `⌕ ${f.value[0]}`;
		case 'collection': return `${'  '.repeat(f.value.split('/').length - 1)}${f.value.split('/').pop()}`;
		case 'tag': return `#${f.value}`;
	}
}

const VIEW_KEY = 'yeda-browser-view';

/** Shows the library browser; `openReader` switches to the reader once a PDF is open. */
/** Returns the Back handler: true if it went back to the list, false if already there. */
export function showBrowser(openReader: () => void): () => boolean {
	const style = h('style', { textContent: STYLE });
	const status = h('div', { className: 'status' });
	const main = h('main');
	const search = h('input', { type: 'search', placeholder: 'Search (author:smith tag:ml|vision …)' });
	const filterButton = h('button');
	const sortButton = h('button', { onclick: () => showSortMenu() });
	const syncButton = button('⟳', () => run(sync));
	const bar = h('div', { className: 'bar' }, filterButton, search, button('Filter', () => run(showFilterForm)),
		sortButton, syncButton, button('⚙', () => run(showSettings)));
	const root = h('div', { className: 'yeda' }, bar, main, status);
	document.body.append(style, root);

	let overview: Overview = { sidebar: [], statuses: [], filter_fields: [], sort_fields: [], storage: [], git: null };
	// Opening the reader reloads the page, so the list's view has to outlive it.
	const saved = JSON.parse(localStorage.getItem(VIEW_KEY) ?? '{}');
	let filter: Filter = saved.filter ?? { kind: 'all' };
	let sort: Sort = saved.sort ?? { field: 'key', descending: false };
	search.value = saved.query ?? '';

	const say = (text: string) => {
		status.textContent = text;
	};
	/** Runs `action`, showing its error instead of throwing. */
	const run = async <T>(action: () => Promise<T>): Promise<T | undefined> => {
		try {
			return await action();
		} catch (e) {
			say(String(e));
		}
	};
	let atList = false;
	const show = (...children: Child[]) => {
		atList = false;
		main.replaceChildren(...children.filter((c): c is Node | string => !!c));
		main.scrollTop = 0;
	};
	const tagColor = (tag: string) => overview.sidebar.find(e => e.filter.kind === 'tag' && e.filter.value === tag)?.color ?? null;
	const chip = (tag: string) => {
		const c = h('span', { className: 'chip' }, tag);
		const color = tagColor(tag);
		if (color) c.style.borderColor = c.style.color = color;
		return c;
	};
	const all = (kind: 'tag' | 'collection') =>
		overview.sidebar.flatMap(e => (e.filter.kind === kind ? [e.filter.value] : []));
	// Android WebView can leave a native suggestion popup on screen after its input is gone.
	const suggestInput = (values: string[], props: Record<string, unknown> = {}, alternatives = false) => {
		const input = h('input', { autocomplete: 'off', ...props });
		const list = h('ul', { className: 'suggestions', hidden: true });
		const update = () => {
			const prefix = alternatives ? input.value.slice(0, input.value.lastIndexOf('|') + 1) : '';
			const typed = input.value.slice(prefix.length).trim().toLowerCase();
			const picked = alternatives ? new Set(prefix.split('|').map(v => v.trim())) : undefined;
			const matches = values.filter(v => v !== input.value && !picked?.has(v) && v.toLowerCase().includes(typed));
			list.replaceChildren(...matches.map(v => h('li', {
				onmousedown: (e: Event) => e.preventDefault(),
				onclick: () => {
					if (alternatives) {
						input.value = prefix + v + '|';
						update();
					} else {
						input.value = v;
						list.hidden = true;
					}
				},
			}, v)));
			list.hidden = matches.length === 0;
		};
		input.addEventListener('focus', () => {
			if (alternatives) {
				const value = input.value.trimEnd();
				if (value && !value.endsWith('|')) input.value = value + '|';
			}
			update();
		});
		input.addEventListener('input', update);
		input.addEventListener('blur', () => {
			if (alternatives) input.value = input.value.replace(/[|\s]+$/, '');
			list.hidden = true;
		});
		return [input, h('span', { className: 'suggest' }, input, list)] as const;
	};

	async function refresh() {
		overview = await invoke<Overview>('refresh');
		filterButton.textContent = `${filterLabel(filter).trim()} ▾`;
		filterButton.onclick = showSidebar;
		syncButton.hidden = !overview.git;
		sortButton.textContent = `${sort.descending ? '▼' : '▲'} ${overview.sort_fields.find(([f]) => f === sort.field)?.[1] ?? sort.field}`;
	}

	/** Enter on the current field reverses the order. */
	function showSortMenu() {
		show(h('ul', {}, ...overview.sort_fields.map(([field, label]) => h('li', {
			onclick: () => run(async () => {
				sort = { field, descending: field === sort.field && !sort.descending };
				await refresh();
				await showList();
			}),
		}, `${field === sort.field ? (sort.descending ? '▼ ' : '▲ ') : ''}${label}`))));
	}

	/** A form view of the search query: one input per field, then free text. */
	async function showFilterForm() {
		const parsed = await invoke<{ values: string[]; other: [string, string][]; free: string }>('parse_query', { query: search.value });
		const suggestions = await invoke<Record<string, string[]>>('filter_suggestions');
		const inputs = overview.filter_fields.map(([name, label], i) => {
			const [input, field] = suggestInput(suggestions[name] ?? [], {
				value: parsed.values[i],
			}, true);
			return [name, label, input, field] as const;
		});
		const free = h('input', { value: parsed.free });
		const apply = () => run(async () => {
			search.value = await invoke<string>('compose_query', {
				values: inputs.map(([, , input]) => input.value), other: parsed.other, free: free.value,
			});
			await showList();
		});
		show(h('h2', {}, 'Filter'),
			h('table', {}, ...inputs.map(([, label, , field]) => h('tr', {}, h('td', {}, label), h('td', {}, field))),
				h('tr', {}, h('td', {}, 'Text'), h('td', {}, free))),
			h('div', { className: 'actions' }, button('Apply', apply), button('Cancel', () => run(showList))));
	}

	async function showList() {
		const rows = await invoke<Row[]>('list', { filter, query: search.value, sort });
		localStorage.setItem(VIEW_KEY, JSON.stringify({ filter, sort, query: search.value }));
		const list = h('ul', { className: 'references' }, ...rows.map(r => h('li', { onclick: () => run(() => showDetails(r.key)) },
			h('div', {}, `${GLYPHS[r.status] ?? '?'} `, r.title || r.key),
			h('div', { className: 'meta' }, [r.authors[0]?.split(',')[0], r.year].filter(Boolean).join(' · '),
				r.has_pdf ? '' : ' · no PDF'),
			r.tags.length > 0 && h('div', {}, ...r.tags.map(chip)))));
		const saveSearch = search.value.trim() && button('Save this search', () => run(async () => {
			const name = window.prompt('Name for this search');
			if (!name) return;
			await invoke('save_search', { name, query: search.value, sort, old: null });
			filter = { kind: 'search', value: [name, search.value] };
			search.value = '';
			await refresh();
			await showList();
		}));
		show(h('div', { className: 'meta' }, `${rows.length} references`), saveSearch, list);
		atList = true;
		bar.hidden = false;
	}

	/** Android's `window.prompt` ignores its default value, so the current colour needs a form. */
	function showTagColor(tag: string, color: string | null) {
		const text = h('input', { value: color ?? '', placeholder: '#rrggbb or a name like red' });
		const picker = h('input', { type: 'color', style: 'padding: 0; width: 3em; height: 2.5em; vertical-align: middle', value: /^#[0-9a-f]{6}$/i.test(color ?? '') ? color! : '#000000' });
		picker.oninput = () => text.value = picker.value;
		const save = (value: string) => run(async () => {
			await invoke('set_tag_color', { tag, color: value });
			await refresh();
			showSidebar();
		});
		show(h('h2', {}, `Colour for #${tag}`), h('p', {}, picker, ' ', text),
			h('div', { className: 'actions' }, button('Save', () => save(text.value.trim())), button('Remove colour', () => save('')),
				button('Cancel', () => showSidebar())));
		text.focus();
	}

	function showSearchEdit(old: string, query: string, order: Sort | null) {
		const name = h('input', { value: old });
		const text = h('input', { value: query, autocapitalize: 'off' });
		const field = h('select', {}, h('option', { value: '' }, 'unsorted'),
			...overview.sort_fields.map(([f, label]) => h('option', { value: f, selected: f === order?.field }, label)));
		const descending = h('input', { type: 'checkbox', checked: order?.descending ?? false });
		const save = () => run(async () => {
			const sortBy = field.value ? { field: field.value, descending: descending.checked } : null;
			await invoke('save_search', { name: name.value.trim(), query: text.value, sort: sortBy, old });
			filter = { kind: 'search', value: [name.value.trim(), text.value] };
			if (sortBy) sort = sortBy;
			await refresh();
			await showList();
		});
		show(h('h2', {}, 'Saved search'),
			h('table', {}, h('tr', {}, h('td', {}, 'Name'), h('td', {}, name)), h('tr', {}, h('td', {}, 'Query'), h('td', {}, text)),
				h('tr', {}, h('td', {}, 'Sort'), h('td', {}, field, ' ', h('label', { className: 'check' }, descending, ' descending')))),
			h('div', { className: 'actions' }, button('Save', save), button('Cancel', () => showSidebar())));
	}

	function showSidebar() {
		const entries = overview.sidebar.map(({ filter: f, color, sort: order }) => {
			const label = h('span', { style: color ? `color: ${color}` : '' }, filterLabel(f));
			const pick = () => run(async () => {
				filter = f;
				if (order) sort = order;
				await refresh();
				await showList();
			});
			const extra = f.kind === 'tag'
				? button('colour', () => showTagColor(f.value, color))
				: f.kind === 'search' && h('span', {}, button('edit', () => showSearchEdit(f.value[0], f.value[1], order)), ' ',
					button('delete', () => run(async () => {
						if (!window.confirm(`Delete saved search "${f.value[0]}"?`)) return;
						await invoke('delete_search', { name: f.value[0] });
						filter = { kind: 'all' };
						await refresh();
						showSidebar();
					})));
			const li = h('li', {}, label, ' ', extra || null);
			label.onclick = pick;
			label.style.whiteSpace = 'pre';
			return li;
		});
		show(h('ul', {}, ...entries));
	}

	async function showDetails(key: string) {
		const d = await invoke<Details>('details', { key });
		const r = d.ref;
		const back = button('← Back', () => run(showList));
		const reload = () => run(async () => {
			await refresh();
			await showDetails(key);
		});

		const statusSelect = h('select', {},
			...overview.statuses.map(s => h('option', { value: s, selected: s === r.status }, `${GLYPHS[s]} ${s}`)));
		statusSelect.onchange = () => run(async () => {
			await invoke('set_status', { key, status: statusSelect.value });
			await reload();
		});

		const setTags = (tags: string[]) => run(async () => {
			await invoke('set_tags', { key, tags });
			await reload();
		});
		const [tagInput, tagField] = suggestInput(all('tag'), { placeholder: 'Add tag' });
		const tags = h('div', {}, ...r.tags.map((t) => {
			const c = chip(t);
			c.append(' ', h('button', { onclick: () => setTags(r.tags.filter(x => x !== t)) }, '×'));
			return c;
		}), tagField, button('Add', () => tagInput.value.trim() && setTags([...r.tags, tagInput.value.trim()])));

		const [collInput, collField] = suggestInput(all('collection'), { placeholder: 'Collection', value: r.collections[0] ?? '' });
		const setCollection = (collection: string | null) => run(async () => {
			await invoke('set_collection', { key, collection });
			await reload();
		});
		const collection = h('div', {}, collField, button('Move', () => setCollection(collInput.value.trim() || null)),
			r.collections.length > 0 && button('Remove from collection', () => setCollection(null)));

		const fields: [string, unknown][] = [
			['key', key], ['type', r.type], ['authors', r.authors.join('; ')], ['year', r.year], ['doi', r.doi],
			...Object.entries(r.extra ?? {}),
		];
		const count = (p: Pdf) => d.annotations.filter(a => a.pdf === p.id).length;
		const pdfs = [...(r.pdf ?? [])].sort((a, b) => count(b) - count(a));
		const pdfList = h('ul', {}, ...pdfs.map(p => h('li', { className: 'annotation' },
			h('div', {}, p.path.split('/').pop() ?? p.path),
			h('div', { className: 'meta' }, `${p.storage}:${p.path} · ${count(p)} annotations`),
			h('div', { className: 'actions' },
				button('Open', () => run(() => openPdf(key, p.id))),
				button('Extract annotations', () => run(async () => {
					say('reading the PDF…');
					const pdf = new Uint8Array(await invoke<ArrayBuffer>('ref_pdf', { key, pdf: p.id }));
					const regions = await invoke<Region[]>('pdf_image_regions', { key, pdf: p.id });
					const { words, images } = await inspect(pdf, regions);
					const n = await invoke<number>('extract_annotations', { key, pdf: p.id, words, images });
					say(`${n} annotations extracted from the PDF`);
					await showDetails(key);
				})),
				button('Detach', () => run(async () => {
					if (!window.confirm(`Detach ${p.path} and delete its annotations? The file stays where it is.`)) return;
					await invoke('detach_pdf', { key, pdf: p.id });
					await refresh();
					await showDetails(key);
				}))))));
		const table = h('table', {}, ...fields.filter(([, v]) => v !== undefined && v !== '').map(([k, v]) =>
			h('tr', {}, h('td', {}, k), h('td', {}, typeof v === 'string' ? v : JSON.stringify(v)))));

		show(back, h('h2', {}, r.title || key),
			h('div', { className: 'actions' },
				button('Add PDF', () => run(() => attachPdf(key))),
				button(`Annotations (${d.annotations.length})`, () => showAnnotations(d)),
				button(d.note ? 'Note' : 'Add note', () => showText(d, 'note')),
				button('Edit file', () => showText(d, 'raw'))),
			pdfs.length > 0 && pdfList,
			h('p', {}, statusSelect), tags, h('p', {}, collection), table,
			h('div', { className: 'actions' },
				button('Delete reference', () => run(async () => {
					if (!window.confirm(`Delete ${key}, its annotations and notes?`)) return;
					await invoke('delete_ref', { key });
					await refresh();
					await showList();
				}))));
	}

	/** Asks for a password in a masked field and saves it in the Keystore; false if cancelled. */
	function askPassword(label: string, rejected: boolean, git: boolean, save: (secret: string) => Promise<unknown>): Promise<boolean> {
		return new Promise((resolve) => {
			const input = h('input', { type: 'password', autocomplete: 'off' });
			const done = async (ok: boolean) => {
				if (!ok) return resolve(false);
				if (input.value && await run(async () => { await save(input.value); return true; })) resolve(true);
			};
			const exitOnBack = bar.hidden && atList;
			const what = git ? 'fine-grained access token' : 'password';
			show(h('h2', {}, what[0].toUpperCase() + what.slice(1)),
				h('p', {}, rejected ? `The server rejected the ${what} for ${label}.` : `The ${what} for ${label}:`), input,
				git && h('p', { className: 'meta' },
					'On GitHub: Settings → Developer settings → Fine-grained tokens. Repository access: only select repositories, ' +
					'with the library\'s repository chosen. Permissions: Contents, read and write.'),
				h('p', { className: 'meta' }, 'It is kept in the Android Keystore, never in the library.'),
				h('div', { className: 'actions' }, button('OK', () => done(true)), button('Cancel', () => done(false))));
			atList = exitOnBack;
			input.focus();
		});
	}

	async function sync() {
		say('syncing…');
		const result = await withPassword(() => invoke<OpenRef>('git_sync'));
		say(result?.status === 'synced' ? result.message : 'sync cancelled');
		await refresh();
		await showList();
	}

	async function cloneLibrary(url: string, then: () => Promise<void>) {
		const path = await pickFolder();
		if (!path) return;
		say('cloning…');
		const result = await withPassword(() => invoke<OpenRef>('git_clone', { url, path }));
		if (result?.status !== 'synced') {
			say('clone cancelled');
			await showLibraryStep();
			return;
		}
		say(`cloned into ${path}`);
		await refresh();
		await then();
	}

	/** Runs a command that may need a password, asking for it until it succeeds or is cancelled. */
	async function withPassword(call: () => Promise<OpenRef>): Promise<OpenRef | null> {
		for (;;) {
			const result = await call();
			if (result.status === 'needsSignIn') {
				say(`${result.storage} is not signed in to ${result.label}; sign in under Settings → PDF storage`);
				return null;
			}
			if (result.status !== 'needsPassword') return result;
			if (!(await askPassword(result.label, result.rejected, result.account.startsWith('git:'),
				secret => invoke('set_secret', { account: result.account, secret })))) return null;
		}
	}

	async function attachPdf(key: string) {
		if (overview.storage.length === 0) {
			say('no storage in yeda.toml to attach to');
			return;
		}
		const select = h('select', {}, ...overview.storage.map(l => h('option', { value: l }, l)));
		show(h('h2', {}, 'Add PDF'), h('p', {}, 'Storage: ', select),
			h('div', { className: 'actions' },
				button('Choose PDF', () => run(async () => {
					const path = await pickPdf();
					if (!path) return;
					say('attaching…');
					const result = await withPassword(() => invoke<OpenRef>('attach_pdf', { key, path, storage: select.value }));
					if (result) say('attached');
					await refresh();
					await showDetails(key);
				})),
				button('Cancel', () => run(() => showDetails(key)))));
	}

	async function openPdf(key: string, pdf: string) {
		say('opening…');
		const result = await withPassword(() => invoke<OpenRef>('open_ref', { key, pdf }));
		if (!result || result.status === 'needsPassword') {
			await showDetails(key);
			return;
		}
		if (result.status === 'opened') {
			root.remove();
			style.remove();
			openReader();
			return;
		}
		if (result.status !== 'missingStorage') return;
		if (!window.confirm(`Folder for storage "${result.storage}" not found on this device. Pick it now?`)) return;
		const path = await pickFolder();
		if (path) {
			await invoke('set_storage', { name: result.storage, path });
			await openPdf(key, pdf);
		}
	}

	function showAnnotations(d: Details) {
		const items = d.annotations.map((a) => {
			const img = a.image ? h('img', { alt: a.kind }) : null;
			if (img && a.image) {
				invoke<ArrayBuffer>('annotation_image', { key: d.key, pdf: a.pdf, image: a.image })
					.then(buf => img.src = URL.createObjectURL(new Blob([buf], { type: 'image/png' })))
					.catch(e => img.replaceWith(h('div', { className: 'dim' }, String(e))));
			}
			const pdf = (d.ref.pdf?.length ?? 0) > 1 ? d.ref.pdf?.find(p => p.id === a.pdf)?.path.split('/').pop() : undefined;
			const li = h('li', { className: 'annotation' }, h('div', { className: 'meta' }, `${pdf ? `${pdf} · ` : ''}${a.kind} · p.${a.page}`),
				a.text && h('blockquote', {}, a.text), img, a.comment && h('p', {}, a.comment));
			if (a.color) li.style.borderLeftColor = a.color;
			return li;
		});
		show(button('← Back', () => run(() => showDetails(d.key))), h('h2', {}, d.ref.title || d.key),
			items.length ? h('ul', {}, ...items) : h('p', {}, 'No annotations.'));
	}

	function showText(d: Details, which: 'note' | 'raw') {
		const area = h('textarea', { value: which === 'note' ? d.note : d.raw, className: which === 'raw' ? 'mono' : '' });
		const save = () => run(async () => {
			await invoke(which === 'note' ? 'save_note' : 'save_raw', { key: d.key, text: area.value });
			say('saved');
			await refresh();
			await showDetails(d.key);
		});
		show(button('← Back', () => run(() => showDetails(d.key))),
			h('h2', {}, which === 'note' ? `Note (Markdown): ${d.key}` : `refs/${d.key}.toml`), area,
			h('div', { className: 'actions' }, button('Save', save)));
	}

	async function showSetup() {
		bar.hidden = true;
		if (hasFileAccess()) return showLibraryStep();
		show(h('p', {}, 'yeda needs access to all files to read and write the library folder.'),
			button('Grant file access', () => run(async () => {
				await requestFileAccess();
				await showSetup();
			})));
		atList = true;
	}

	async function showLibraryStep() {
		const library = await invoke<string | null>('library');
		bar.hidden = true;
		const step = (...children: Child[]) => {
			show(h('h2', {}, 'Your library'), ...children);
			atList = !library;
		};
		const back = button('← Back', () => run(showLibraryStep));
		step(h('p', {}, 'yeda on the phone opens a library made on a computer with ', h('code', {}, 'yeda init'), '. How is it getting to this phone?'),
			h('div', { className: 'actions' },
				button("It's synced to this phone (Syncthing)", () => run(async () => {
					const path = await pickFolder();
					if (!path) return;
					await invoke('set_library', { path });
					await refresh();
					say('');
					await showStorage(true);
				})),
				button('Clone it with git', () => {
					const url = h('input', { type: 'url', placeholder: 'https://github.com/user/library.git' });
					step(url, h('div', { className: 'actions' },
						button('Clone into an empty folder', () => url.value.trim() && run(() => cloneLibrary(url.value.trim(), () => showStorage(true)))),
						back));
				}),
				button("I don't have a library yet", () => step(
					h('p', {}, 'Install yeda on a computer and run ', h('code', {}, 'yeda init'),
						'. Choose a Git remote or Syncthing there so the library reaches this phone, then come back.'),
					back)),
				!!library && button('← Back', () => run(showSettings))));
	}

	async function showStorage(wizard: boolean) {
		const rows = await invoke<StorageRow[]>('storage_list');
		const items = rows.map(({ name, label, pdfs, kind, state }) => {
			const action = kind === 'local' ? (state === 'ready' ? 'Change folder' : 'Choose folder')
				: kind === 'webdav' ? 'Enter password' : 'Sign in to Dropbox';
			return h('li', {}, h('strong', {}, name), h('div', { className: 'meta' }, `${label} · ${pdfs} PDFs`),
				h('div', { className: 'meta' }, STORAGE_STATE[state]),
				button(action, () => run(async () => {
					switch (kind) {
						case 'local': {
							const path = await pickFolder();
							if (!path) return;
							await invoke('set_storage', { name, path });
							if (!wizard) await refresh();
							break;
						}
						case 'webdav':
							if (!(await askPassword(label, false, false, password => invoke('connect_webdav', { name, password })))) {
								await showStorage(wizard);
								return;
							}
							break;
						case 'dropbox': {
							const token = await signInDropbox();
							if (!token) return say('Dropbox sign-in cancelled');
							await invoke('connect_dropbox', { name, token });
							break;
						}
					}
					say(`connected ${name}`);
					await showStorage(wizard);
				})));
		});
		bar.hidden = wizard;
		show(h('h2', {}, 'PDF storage'),
			h('p', {}, "Where this library's PDFs are kept. Connect each one you want to read on this phone."),
			items.length ? h('ul', {}, ...items) : h('p', {}, 'This library has no PDF storage yet. Add one here, or on the computer with :setup storage.'),
			h('div', { className: 'actions' }, button('Add storage', () => showAddStorage(wizard)), wizard
				? button('Done', () => run(async () => { await refresh(); await showList(); }))
				: button('← Back', () => run(showSettings))));
	}

	async function showSettings() {
		if (!hasFileAccess()) return showSetup();
		const library = await invoke<string | null>('library');
		bar.hidden = false;
		show(button('← Back', () => run(showList)), h('h2', {}, 'Library'), h('p', {}, library ?? 'None chosen'),
			button('Change library', () => run(showLibraryStep)),
			overview.git && h('section', {}, h('h2', {}, 'Git'), h('p', {}, overview.git), button('Sync now', () => run(sync))),
			h('h2', {}, 'PDF storage'),
			h('p', { className: 'meta' }, "Where the library's PDFs are kept, and which ones this phone can open."),
			button('PDF storage', () => run(() => showStorage(false))),
			h('h2', {}, 'Settings file'),
			h('p', { className: 'meta' }, 'settings.toml: the library folder, and [storage] folders on this phone.'),
			button('Edit settings.toml', () => run(showSettingsFile)),
			h('h2', {}, 'Display'), einkToggle(),
			h('h2', {}, 'Help'), button('Search syntax and screens', showHelp),
			h('h2', {}, 'Version'), h('p', {}, `yeda ${await getVersion()}`),
			h('h2', {}, 'Credits'),
			h('p', { className: 'meta' }, 'App icon: Knowledge graph icons created by Jagat Icon - Flaticon (flaticon.com/free-icons/knowledge-graph)'));
	}

	function showAddStorage(wizard: boolean) {
		const field = (placeholder: string, type = 'text') => h('input', { type, placeholder, autocapitalize: 'off' });
		const kinds = { folder: 'Folder on this phone', webdav: 'WebDAV', dropbox: 'Dropbox' };
		const kind = h('select', {}, ...Object.entries(kinds).map(([value, label]) => h('option', { value }, label)));
		const name = field('name, e.g. papers');
		const where = field('https://dav.example.com/pdfs/', 'url'), user = field('user'), password = field('password', 'password');
		const hint = h('p', { className: 'meta' });
		const sync = () => {
			const folder = kind.value === 'folder', dropbox = kind.value === 'dropbox';
			where.hidden = folder;
			user.hidden = password.hidden = folder || dropbox;
			test.textContent = folder ? 'Choose folder and save' : dropbox ? 'Sign in and save' : 'Test and save';
			where.placeholder = dropbox ? 'folder in the Dropbox app folder, e.g. pdfs' : 'https://dav.example.com/pdfs/';
			hint.textContent = folder
				? 'PDFs you add on this phone are copied into this folder. Other devices see the storage by name and choose their own folder for it.'
				: dropbox
					? 'Opens the Dropbox app, or the browser without it; allow yeda there and the storage is saved.'
					: 'Adds or replaces [storage.<name>] in yeda.toml after a test login; the password goes to the Keystore.';
		};
		kind.addEventListener('change', sync);
		const saved = async () => {
			say(`saved storage ${name.value.trim()}`);
			await refresh();
			await showStorage(wizard);
		};
		const test = button('Test and save', () => run(async () => {
			if (kind.value === 'folder') {
				if (!name.value.trim()) throw new Error('give the storage a name');
				const path = await pickFolder();
				if (!path) return;
				await invoke('add_storage_folder', { name: name.value, path });
				await saved();
				return;
			}
			if (kind.value === 'webdav') {
				await invoke('setup_webdav', { name: name.value, url: where.value, user: user.value, password: password.value });
				await saved();
				return;
			}
			if (!name.value.trim()) throw new Error('give the storage a name');
			const token = await signInDropbox();
			if (!token) {
				say('Dropbox sign-in cancelled');
				return;
			}
			await invoke('setup_dropbox', { name: name.value, folder: where.value, token });
			await saved();
		}));
		sync();
		show(h('h2', {}, 'Add storage'), hint, kind, name, where, user, password,
			h('div', { className: 'actions' }, test, button('← Back', () => run(() => showStorage(wizard)))));
	}

	function einkToggle() {
		const box = h('input', { type: 'checkbox', checked: einkMode() });
		box.addEventListener('change', () => setEinkMode(box.checked));
		return h('label', { className: 'check' }, box,
			' E-ink screen: in the reader, pages turn instead of scrolling, nothing animates, and ink is black.');
	}

	function showHelp() {
		const section = (title: string, ...lines: string[]) => [h('h2', {}, title), h('ul', {}, ...lines.map(l => h('li', {}, l)))];
		show(button('← Back', () => run(showSettings)),
			...section('Search',
				'Words separated by spaces must all match (AND), in any field, fuzzily.',
				'a|b matches either (OR); !word excludes it (NOT).',
				'field:value searches one field: author, title, year, tag, coll, status, type, doi, key, pdf (yes or no), or any field of the reference.',
				'Quote values with spaces: status:"To Read". An empty value ("") finds references without that field.',
				'Values are fuzzy; ^ and $ anchor them: status:"^Read$".'),
			...section('Browsing',
				'The first button picks a collection, tag or saved search; "Save this search" under a search keeps it with the current sort, and edit there changes its name, query or sort.',
				'Filter opens a form with one box per field and suggestions from the library.',
				'The sort button picks the order; picking the current field again reverses it.'),
			...section('A reference',
				'Open PDF reads and annotates it; annotations are saved to the library as you go.',
				'Status, tags and collection are set on the reference page; tag colours from the sidebar.',
				'Extract annotations from PDF imports the annotations already embedded in the file.'),
			...section('Sync', '⟳ commits, pulls and pushes the library with git, when the library folder is a git repository.'));
	}

	async function showSettingsFile() {
		const area = h('textarea', { value: await invoke<string>('settings_text'), className: 'mono' });
		show(button('← Back', () => run(showSettings)), h('h2', {}, 'settings.toml'), area,
			h('div', { className: 'actions' }, button('Save', () => run(async () => {
				await invoke('save_settings_text', { text: area.value });
				say('settings saved');
				await refresh();
				await showSettings();
			}))));
	}

	search.addEventListener('input', () => run(showList));
	run(async () => {
		if (!hasFileAccess() || !(await invoke<string | null>('library'))) {
			await showSetup();
		} else {
			await refresh();
			await showList();
		}
	});
	return () => !atList && (run(showList), true);
}
