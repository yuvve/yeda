interface OutlineItem {
	title: string;
	location?: { position?: { pageIndex: number } };
	items?: OutlineItem[];
}

interface JumpAnnotation {
	id: string;
	type: string;
	sortIndex: string;
	pageLabel?: string;
	color?: string;
	text?: string;
	comment?: string;
}

interface OutlineView {
	initializedPromise: Promise<unknown>;
	_updateOutlineData(): void;
	_documentData: {
		setOutlineActive(active: boolean): void;
		_resolveOutline(): Promise<unknown> | null;
	};
}

export interface JumpReader {
	_state: { outline: OutlineItem[] | null; annotations: JumpAnnotation[] };
	navigate(location: object, options?: object): void;
	focusView(): void;
}

export interface Entry {
	label: string;
	search?: string;
	detail: string;
	color?: string;
	indent: number;
	go: () => void;
}

/** Where `query` matches `text` as a subsequence, and how well; null when it doesn't. */
export function fuzzyMatch(query: string, text: string): { score: number; indices: number[] } | null {
	const q = query.toLowerCase();
	const t = text.toLowerCase();
	const indices: number[] = [];
	let score = 0;
	let at = 0;
	let streak = 0;
	for (const ch of q) {
		const i = t.indexOf(ch, at);
		if (i < 0) return null;
		streak = i === at ? streak + 1 : 0;
		score += 1 + streak * 2 + (i === 0 || /\W/.test(t[i - 1]) ? 3 : 0) - Math.min(i - at, 5) * 0.1;
		for (let k = 0; k < ch.length; k++) indices.push(i + k);
		at = i + ch.length;
	}
	return { score: score - t.length * 0.01, indices };
}

/** `text` as text nodes and, for the chars at `indices`, `<mark>` elements. Built from nodes, since labels come from PDFs. */
function highlighted(text: string, indices: number[]): Node[] {
	const marks = new Set(indices);
	const nodes: Node[] = [];
	let run = '';
	let marked = false;
	const flush = () => {
		if (!run) return;
		if (marked) {
			const mark = document.createElement('mark');
			mark.style.cssText = 'background:transparent;color:inherit;font-weight:bold;text-decoration:underline';
			mark.textContent = run;
			nodes.push(mark);
		} else nodes.push(document.createTextNode(run));
		run = '';
	};
	for (let i = 0; i < text.length; i++) {
		const hit = marks.has(i);
		if (hit !== marked) {
			flush();
			marked = hit;
		}
		run += text[i];
	}
	flush();
	return nodes;
}

function tocEntries(reader: JumpReader): Entry[] {
	const entries: Entry[] = [];
	const walk = (items: OutlineItem[], indent: number) => {
		for (const item of items) {
			const { location } = item;
			if (location) {
				const page = location.position ? String(location.position.pageIndex + 1) : '';
				entries.push({
					label: item.title,
					detail: page,
					indent,
					go: () => reader.navigate(location, { block: 'start' }),
				});
			}
			walk(item.items ?? [], indent + 1);
		}
	};
	walk(reader._state.outline ?? [], 0);
	return entries;
}

function annotationEntries(reader: JumpReader): Entry[] {
	return [...reader._state.annotations]
		.sort((a, b) => (a.sortIndex < b.sortIndex ? -1 : a.sortIndex > b.sortIndex ? 1 : 0))
		.map(a => ({
			label: [a.text, a.comment].filter(Boolean).join(' — ') || `(${a.type})`,
			detail: `${a.type} p. ${a.pageLabel ?? ''}`,
			color: a.color,
			indent: 0,
			go: () => reader.navigate({ annotationID: a.id }),
		}));
}

let open = false;

/** Returns a function that replaces the entries while the popup is open; undefined when one already is. */
export function showPopup(reader: JumpReader, title: string, entries: Entry[], empty: string) {
	if (open) return;
	open = true;
	let closed = false;

	const overlay = document.createElement('div');
	overlay.style.cssText = 'position:fixed;inset:0;z-index:10000;display:flex;justify-content:center;align-items:flex-start;padding-top:10vh;background:rgba(0,0,0,.3)';
	const box = document.createElement('div');
	box.style.cssText = 'width:min(640px,90vw);max-height:70vh;display:flex;flex-direction:column;background:Canvas;color:CanvasText;border:1px solid GrayText;border-radius:6px;font:14px sans-serif;box-shadow:0 8px 32px rgba(0,0,0,.4)';
	const input = document.createElement('input');
	input.placeholder = title;
	input.style.cssText = 'padding:10px;border:0;border-bottom:1px solid GrayText;background:transparent;color:inherit;font:inherit;outline:none';
	const list = document.createElement('div');
	list.style.cssText = 'overflow-y:auto';
	box.append(input, list);
	overlay.append(box);

	let shown: { entry: Entry; indices: number[] }[] = [];
	let pick = 0;

	const render = () => {
		list.replaceChildren();
		if (!shown.length) {
			list.append(Object.assign(document.createElement('div'), {
				textContent: entries.length ? 'No match' : empty,
				style: 'padding:10px;color:GrayText',
			}));
			return;
		}
		shown.forEach(({ entry, indices }, i) => {
			const row = document.createElement('div');
			row.style.cssText = `display:flex;gap:8px;padding:6px 10px 6px ${10 + entry.indent * 16}px;cursor:pointer;${i === pick ? 'background:Highlight;color:HighlightText' : ''}`;
			if (entry.color) {
				const swatch = document.createElement('span');
				swatch.style.cssText = `flex:none;width:10px;height:10px;margin-top:4px;border-radius:2px;background:${entry.color}`;
				row.append(swatch);
			}
			const label = document.createElement('span');
			// A search text that does not start with the label has indices that do not point into it.
			const inLabel = entry.search === undefined || entry.search.startsWith(entry.label);
			label.append(...highlighted(entry.label, inLabel ? indices.filter(at => at < entry.label.length) : []));
			label.style.cssText = 'flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap';
			const detail = Object.assign(document.createElement('span'), { textContent: entry.detail });
			detail.style.cssText = 'flex:none;opacity:.7';
			row.append(label, detail);
			row.addEventListener('mousedown', (e) => {
				e.preventDefault();
				choose(entry);
			});
			list.append(row);
			if (i === pick) row.scrollIntoView({ block: 'nearest' });
		});
	};

	const filter = () => {
		const query = input.value.trim();
		shown = query
			? entries
				.map(entry => ({ entry, match: fuzzyMatch(query, entry.search ?? entry.label) }))
				.flatMap(({ entry, match }) => match ? [{ entry, score: match.score, indices: match.indices }] : [])
				.sort((a, b) => b.score - a.score)
				.map(({ entry, indices }) => ({ entry, indices }))
			: entries.map(entry => ({ entry, indices: [] }));
		pick = 0;
		render();
	};

	const close = () => {
		overlay.remove();
		open = false;
		closed = true;
		reader.focusView();
	};
	const choose = (entry: Entry) => {
		close();
		entry.go();
	};

	input.addEventListener('input', filter);
	input.addEventListener('keydown', (event) => {
		event.stopPropagation();
		const down = event.key === 'ArrowDown' || (event.ctrlKey && event.key === 'n');
		const up = event.key === 'ArrowUp' || (event.ctrlKey && event.key === 'p');
		if (event.key === 'Escape') close();
		else if (event.key === 'Enter') {
			if (shown[pick]) choose(shown[pick].entry);
		}
		else if (down || up) {
			pick = Math.max(0, Math.min(shown.length - 1, pick + (down ? 1 : -1)));
			render();
		}
		else return;
		event.preventDefault();
	});
	input.addEventListener('blur', () => {
		if (open) close();
	});

	document.body.append(overlay);
	filter();
	input.focus();

	return (newEntries: Entry[], newEmpty: string) => {
		if (closed) return;
		entries = newEntries;
		empty = newEmpty;
		filter();
	};
}

// The reader only loads the outline while the sidebar shows it, and cancels the load when the sidebar changes.
async function loadOutline(reader: JumpReader) {
	// The reader's own initializedPromise never resolves; the view's does.
	const view = (reader as unknown as { _primaryView: OutlineView })._primaryView;
	await view.initializedPromise;
	view._updateOutlineData = () => view._documentData.setOutlineActive(true);
	view._updateOutlineData();
	await view._documentData._resolveOutline();
}

export function showToc(reader: JumpReader) {
	const none = 'This PDF has no table of contents';
	if (reader._state.outline !== null) {
		showPopup(reader, 'Jump to section', tocEntries(reader), none);
		return;
	}
	const update = showPopup(reader, 'Jump to section', [], 'Loading the table of contents…');
	if (!update) return;
	loadOutline(reader)
		.catch(console.error)
		.finally(() => update(tocEntries(reader), none));
}

export function showAnnotations(reader: JumpReader) {
	showPopup(reader, 'Jump to annotation', annotationEntries(reader), 'No annotations');
}

/** The section the last step went to, and the page the view showed once it had arrived. */
let stepped: { index: number; page: number } | undefined;

/**
 * Jumps to the next (`direction` 1) or previous (-1) section. `page` is the 0-based page shown.
 * A section can start low on a page, so after a step the next one counts from that section
 * for as long as the view stays on the page it landed on.
 */
export async function stepSection(reader: JumpReader, page: number, currentPage: () => number, direction: 1 | -1) {
	if (reader._state.outline === null) await loadOutline(reader).catch(console.error);
	const sections: { pageIndex: number; location: object }[] = [];
	const walk = (items: OutlineItem[]) => {
		for (const { location, items: children } of items) {
			const pageIndex = location?.position?.pageIndex;
			if (location && pageIndex !== undefined) sections.push({ pageIndex, location });
			walk(children ?? []);
		}
	};
	walk(reader._state.outline ?? []);
	let index: number;
	if (stepped && stepped.page === page && sections[stepped.index]) index = stepped.index + direction;
	else if (direction === 1) index = sections.findIndex(s => s.pageIndex > page);
	else index = sections.findLastIndex(s => s.pageIndex < page);
	const target = sections[index];
	if (!target) return;
	reader.navigate(target.location, { block: 'start' });
	stepped = { index, page };
	setTimeout(() => {
		if (stepped?.index === index) stepped.page = currentPage();
	}, 400);
}
