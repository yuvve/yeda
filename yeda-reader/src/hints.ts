export interface Hint {
	key: string;
	text: string;
	/** `true` marks the current choice; a string says what state it is in. */
	status?: boolean | string;
}

let box: HTMLDivElement | undefined;

/** Lists the keys that can follow `prefix`; it stays until the next key or a click. */
export function showHints(prefix: string, hints: Hint[]) {
	if (!box) {
		box = document.createElement('div');
		box.setAttribute('role', 'status');
		box.style.cssText = 'position:fixed;right:8px;bottom:8px;z-index:10000;padding:6px 10px;background:Canvas;color:CanvasText;border:1px solid GrayText;border-radius:4px;font:12px monospace;box-shadow:0 4px 16px rgba(0,0,0,.35);pointer-events:none';
		document.body.append(box);
		window.addEventListener('pointerdown', hideHints, true);
	}
	box.replaceChildren(...hints.map(({ key, text, status }) => {
		const row = document.createElement('div');
		const name = Object.assign(document.createElement('b'), { textContent: `${prefix}${key}` });
		name.style.cssText = 'display:inline-block;min-width:3.5ch;margin-right:1ch';
		row.append(name, text);
		if (status !== undefined && status !== false) {
			const mark = Object.assign(document.createElement('span'), { textContent: status === true ? ' \u25cf' : ` (${status})` });
			mark.style.cssText = 'opacity:.7';
			row.append(mark);
			if (status === true) row.style.fontWeight = 'bold';
		}
		return row;
	}));
	box.hidden = false;
}

export function hideHints() {
	if (box) box.hidden = true;
}
