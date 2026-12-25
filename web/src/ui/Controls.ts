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

/** Returns the once and fps values the inputs hold at mount, which are not
 *  always the defaults in the HTML: a browser can restore them on reload. */
export function mountControls(opts: ControlsOpts): { once: boolean; fps: number } {
	const buttons = Array.from(
		opts.modeRoot.querySelectorAll<HTMLButtonElement>('button[data-mode]'),
	);
	mountRovingRadio({
		buttons,
		checked: buttons.findIndex((b) => b.getAttribute('aria-checked') === 'true'),
		isSelectable: (idx) => !!buttons[idx]?.getAttribute('data-mode'),
		onSelect: (idx) => opts.onModeChange(buttons[idx]?.getAttribute('data-mode') as Mode),
	});

	const readOnce = (): boolean => {
		const { checked } = opts.onceCheckbox;
		const label = opts.onceCheckbox.closest('.opt')?.querySelector('.check__box');
		if (label) label.textContent = checked ? '[x]' : '[ ]';
		return checked;
	};
	const readFps = (): number => {
		const n = Number(opts.fpsInput.value);
		opts.fpsValue.textContent = String(n);
		return n;
	};

	opts.onceCheckbox.addEventListener('change', () => opts.onOnceChange(readOnce()));
	opts.fpsInput.addEventListener('input', () => opts.onFpsChange(readFps()));

	return { once: readOnce(), fps: readFps() };
}
