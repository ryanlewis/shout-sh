// PresetPicker — a chips group for palette presets. Empty string means
// "no preset" (falls back to bare color / cfonts defaults).

import { mountRovingRadio } from './rovingRadio.js';

// Keep in sync with shout-core/src/presets.rs::PRESETS. The server is the
// source of truth at runtime; this list only drives the chips UI.
export const PRESETS = [
	'sunset',
	'ocean',
	'mint',
	'candy',
	'matrix',
	'mono',
	'neon',
	'ember',
] as const;

export type PresetName = (typeof PRESETS)[number] | '';

export interface PresetPickerHandle {
	setDisabled(disabled: boolean): void;
}

export function mountPresetPicker(
	root: HTMLElement,
	initial: PresetName,
	onChange: (preset: PresetName) => void,
): PresetPickerHandle {
	root.innerHTML = '';
	const entries: { name: PresetName; label: string }[] = [
		{ name: '', label: 'none' },
		...PRESETS.map((p) => ({ name: p as PresetName, label: p })),
	];
	const buttons = entries.map((entry) => {
		const btn = document.createElement('button');
		btn.type = 'button';
		btn.setAttribute('role', 'radio');
		btn.setAttribute('data-preset', entry.name);
		btn.textContent = entry.label;
		root.appendChild(btn);
		return btn;
	});
	const radio = mountRovingRadio({
		buttons,
		checked: entries.findIndex((e) => e.name === initial),
		selectOnEnterSpace: true,
		onSelect: (idx) => {
			const entry = entries[idx];
			if (entry) onChange(entry.name);
		},
	});

	return {
		setDisabled(disabled) {
			root.classList.toggle('chips--disabled', disabled);
			root.setAttribute('aria-disabled', String(disabled));
			// Re-derive the roving tab stop from the selection (first chip if
			// none) so disable→enable restores keyboard reachability.
			const stop = Math.max(0, radio.checked());
			buttons.forEach((btn, idx) => {
				btn.disabled = disabled;
				btn.setAttribute('tabindex', !disabled && idx === stop ? '0' : '-1');
			});
		},
	};
}
