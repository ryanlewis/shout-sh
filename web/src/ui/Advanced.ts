// Advanced options panel: letter-spacing, padding, max-length, background.
// The panel itself is a <details> element in the HTML; this module just wires
// its inputs to callbacks.

export interface AdvancedState {
	letterSpacing: number;
	maxLength: number;
	padding: number;
	background: string;
}

export interface AdvancedOpts {
	letterSpacingInput: HTMLInputElement;
	letterSpacingValue: HTMLElement;
	paddingInput: HTMLInputElement;
	paddingValue: HTMLElement;
	maxLengthInput: HTMLInputElement;
	backgroundSelect: HTMLSelectElement;
	onChange: (state: AdvancedState) => void;
}

/** Returns the state the inputs hold at mount, which is not always the
 *  defaults in the HTML: a browser can restore them on reload. */
export function mountAdvanced(opts: AdvancedOpts): AdvancedState {
	const read = (): AdvancedState => {
		const letterSpacing = Number(opts.letterSpacingInput.value);
		opts.letterSpacingValue.textContent = String(letterSpacing);
		const padding = Number(opts.paddingInput.value);
		opts.paddingValue.textContent = String(padding);
		const raw = Number(opts.maxLengthInput.value);
		const maxLength = Number.isFinite(raw) ? Math.max(0, Math.min(200, Math.trunc(raw))) : 0;
		return { letterSpacing, maxLength, padding, background: opts.backgroundSelect.value };
	};
	const publish = (): void => opts.onChange(read());

	opts.letterSpacingInput.addEventListener('input', publish);
	opts.paddingInput.addEventListener('input', publish);
	opts.maxLengthInput.addEventListener('input', publish);
	opts.backgroundSelect.addEventListener('change', publish);

	return read();
}

/// Named ANSI colors → CSS colors, for the playground preview background.
/// Server rendering uses cfonts' own BG SGR; this map only mirrors it in-browser.
export const BG_CSS: Record<string, string> = {
	'': 'transparent',
	black: '#000000',
	red: '#aa0000',
	green: '#00aa00',
	yellow: '#aa5500',
	blue: '#0000aa',
	magenta: '#aa00aa',
	cyan: '#00aaaa',
	white: '#aaaaaa',
	gray: '#555555',
	redbright: '#ff5555',
	greenbright: '#55ff55',
	yellowbright: '#ffff55',
	bluebright: '#5555ff',
	magentabright: '#ff55ff',
	cyanbright: '#55ffff',
	whitebright: '#ffffff',
};
