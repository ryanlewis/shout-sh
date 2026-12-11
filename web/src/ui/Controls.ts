// Wires up the mode radio group, once checkbox, and fps slider to callbacks.

import type { PlaygroundCfg } from '../wasm.js';
import { mountRovingRadio } from './rovingRadio.js';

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
	mountRovingRadio({
		buttons,
		checked: buttons.findIndex((b) => b.getAttribute('aria-checked') === 'true'),
		isSelectable: (idx) => !!buttons[idx]?.getAttribute('data-mode'),
		onSelect: (idx) => opts.onModeChange(buttons[idx]?.getAttribute('data-mode') as Mode),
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
