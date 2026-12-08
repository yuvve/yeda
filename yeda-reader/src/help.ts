import { Entry, JumpReader, showPopup } from './jump';
import type { Binding, KeyScheme, VimReader } from './vim';

const modifierLabels: Record<string, string> = { C: 'Ctrl', A: 'Alt', S: 'Shift' };

export function keyLabel(key: string): string {
	return key.replace(/^([CAS])-(.+)$/, (_, modifier: string, name: string) =>
		`${modifierLabels[modifier]}-${name.length === 1 ? name.toUpperCase() : name}`);
}

function keysOf(binding: Binding, scheme: KeyScheme): string {
	if (scheme === 'non-vim') {
		if (!binding.nonVim) return '';
		return binding.label ?? binding.nonVim.map(shortcut =>
			shortcut.split(' ').map(keyLabel).join(' ')).join(' / ');
	}
	if (binding.label) return binding.label;
	const keys = (binding.keys ?? []).map(key => key.replace(/^C-/, 'Ctrl-'));
	return keys.join(keys.every(key => key.length === 1) ? '' : ' ');
}

export function showHelp(reader: VimReader & JumpReader, bindings: Binding[], scheme: KeyScheme) {
	const entries: Entry[] = bindings.flatMap((binding) => {
		const keys = keysOf(binding, scheme);
		if (!keys) return [];
		return [{
			label: binding.help,
			search: `${binding.help} ${keys}`,
			detail: keys,
			indent: 0,
			go: () => {
				if (binding.run) binding.run(reader, false, 1);
			},
		}];
	});
	showPopup(reader, 'Search keybinds', entries, 'No keybinds');
}
