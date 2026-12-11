// Wires up the mode radio group, once checkbox, and fps slider to callbacks.

import type { PlaygroundCfg } from '../wasm.js';

export type Mode = PlaygroundCfg['mode'];

export interface ControlsOpts {
	modeRoot: HTMLElement;
	onceCheckbox: HTMLInputElement;
	fpsInput: HTMLInputElement;
	fpsValue: HTMLElement;
	onModeChange: (mode: Mode) => void;
	onOnceChange: (once: boolean) => void;
	onFpsChange: (fps: number) => void;
}

export function mountControls(opts: ControlsOpts): void {
	const buttons = Array.from(
		opts.modeRoot.querySelectorAll<HTMLButtonElement>('button[data-mode]'),
	);
	const select = (btn: HTMLButtonElement): void => {
		const mode = btn.getAttribute('data-mode') as Mode | null;
		if (!mode || btn.getAttribute('aria-checked') === 'true') return;
		for (const b of buttons) {
			b.setAttribute('aria-checked', String(b === btn));
			b.setAttribute('tabindex', b === btn ? '0' : '-1');
		}
		opts.onModeChange(mode);
	};

	// Roving tab stop: one Tab reaches the group, on the checked mode (or
	// the first if none is checked); arrows/Home/End move and select.
	const checked = buttons.findIndex((b) => b.getAttribute('aria-checked') === 'true');
	buttons.forEach((btn, idx) => {
		btn.setAttribute('tabindex', idx === Math.max(0, checked) ? '0' : '-1');
		btn.addEventListener('click', () => select(btn));
		btn.addEventListener('keydown', (e) => {
			// Leave modified keys (e.g. Alt+Left = browser Back) to the browser.
			if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
			const last = buttons.length - 1;
			let next: number;
			if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = idx === last ? 0 : idx + 1;
			else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp')
				next = idx === 0 ? last : idx - 1;
			else if (e.key === 'Home') next = 0;
			else if (e.key === 'End') next = last;
			else return;
			e.preventDefault();
			const target = buttons[next];
			if (!target) return;
			target.focus();
			select(target);
		});
	});

	opts.onceCheckbox.addEventListener('change', () => {
		const checked = opts.onceCheckbox.checked;
		const label = opts.onceCheckbox.closest('.opt')?.querySelector('.check__box');
		if (label) label.textContent = checked ? '[x]' : '[ ]';
		opts.onOnceChange(checked);
	});

	opts.fpsInput.addEventListener('input', () => {
		const n = Number(opts.fpsInput.value);
		opts.fpsValue.textContent = String(n);
		opts.onFpsChange(n);
	});
}
