// PresetPicker — a chips group for palette presets. Empty string means
// "no preset" (falls back to bare color / cfonts defaults).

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
	let current: PresetName = initial;

	const entries: { name: PresetName; label: string }[] = [
		{ name: '', label: 'none' },
		...PRESETS.map((p) => ({ name: p as PresetName, label: p })),
	];

	// Roving tab stop starts on the checked chip, or the first if none matches.
	const tabStop = Math.max(
		0,
		entries.findIndex((e) => e.name === initial),
	);
	const buttons: HTMLButtonElement[] = entries.map((entry, idx) => {
		const btn = document.createElement('button');
		btn.type = 'button';
		btn.setAttribute('role', 'radio');
		btn.setAttribute('data-preset', entry.name);
		btn.setAttribute('tabindex', idx === tabStop ? '0' : '-1');
		btn.textContent = entry.label;
		btn.addEventListener('click', () => select(entry.name));
		btn.addEventListener('keydown', (e) => onKey(e, idx));
		root.appendChild(btn);
		return btn;
	});

	const select = (name: PresetName): void => {
		if (current === name) return;
		current = name;
		for (const btn of buttons) {
			const isSel = btn.getAttribute('data-preset') === name;
			btn.setAttribute('aria-checked', String(isSel));
			btn.setAttribute('tabindex', isSel ? '0' : '-1');
		}
		onChange(name);
	};

	const onKey = (e: KeyboardEvent, idx: number): void => {
		let next: number | null = null;
		if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = (idx + 1) % entries.length;
		else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp')
			next = (idx - 1 + entries.length) % entries.length;
		else if (e.key === 'Home') next = 0;
		else if (e.key === 'End') next = entries.length - 1;
		else if (e.key === 'Enter' || e.key === ' ') {
			const entry = entries[idx];
			if (entry) select(entry.name);
			e.preventDefault();
			return;
		}
		// Leave modified navigation keys (e.g. Alt+Left = browser Back) to the browser.
		const modified = e.altKey || e.ctrlKey || e.metaKey || e.shiftKey;
		if (next !== null && !modified) {
			e.preventDefault();
			const target = buttons[next];
			const entry = entries[next];
			if (target && entry) {
				target.focus();
				select(entry.name);
			}
		}
	};

	for (const btn of buttons) {
		const isSel = btn.getAttribute('data-preset') === initial;
		btn.setAttribute('aria-checked', String(isSel));
	}

	return {
		setDisabled(disabled) {
			root.classList.toggle('chips--disabled', disabled);
			root.setAttribute('aria-disabled', String(disabled));
			// Re-derive the roving tab stop from `current` (first chip if it
			// matches none) so disable→enable restores keyboard reachability.
			const stop = Math.max(
				0,
				entries.findIndex((e) => e.name === current),
			);
			buttons.forEach((btn, idx) => {
				btn.disabled = disabled;
				btn.setAttribute('tabindex', !disabled && idx === stop ? '0' : '-1');
			});
		},
	};
}
