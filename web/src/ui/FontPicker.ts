// FontPicker — keyboard-navigable list. Arrow keys move focus, Enter/click
// selects. Fires onChange(fontName) whenever the selection changes.

import { mountRovingRadio } from './rovingRadio.js';

export const FONTS = [
	'block',
	'slick',
	'tiny',
	'grid',
	'pallet',
	'shade',
	'chrome',
	'simple',
	'simpleblock',
	'3d',
	'simple3d',
	'huge',
	'console',
] as const;

export type FontName = (typeof FONTS)[number];

export function mountFontPicker(
	root: HTMLElement,
	initial: FontName,
	onChange: (font: FontName) => void,
): void {
	root.innerHTML = '';
	const buttons = FONTS.map((name) => {
		const btn = document.createElement('button');
		btn.type = 'button';
		btn.setAttribute('role', 'radio');
		btn.setAttribute('data-font', name);
		btn.textContent = name;
		root.appendChild(btn);
		return btn;
	});
	mountRovingRadio({
		buttons,
		checked: FONTS.indexOf(initial),
		selectOnEnterSpace: true,
		onSelect: (idx) => {
			const name = FONTS[idx];
			if (name) onChange(name);
		},
	});
}
