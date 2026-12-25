// Bootstrap the playground: load wasm, mount UI, drive Preview from state.

import { loadWasm } from './wasm.js';
import type { PlaygroundCfg } from './wasm.js';
import { buildCurl, type UrlState } from './urls.js';
import { Preview } from './ui/Preview.js';
import { mountFontPicker, type FontName } from './ui/FontPicker.js';
import { mountPresetPicker, type PresetName } from './ui/PresetPicker.js';
import { mountControls, type Mode } from './ui/Controls.js';
import { mountCurlSnippet } from './ui/CurlSnippet.js';
import { mountShouter } from './ui/Shouter.js';
import { mountBlockCaret } from './ui/BlockCaret.js';
import { mountAdvanced, BG_CSS } from './ui/Advanced.js';

// Substituted at build time by esbuild's `define`; see web/esbuild.config.mjs.
declare const __WASM_URL__: string;
const WASM_URL = __WASM_URL__;

async function main(): Promise<void> {
	const frame = must<HTMLElement>('#frame');
	const textIn = must<HTMLInputElement>('#text-in');
	const fontRoot = must<HTMLElement>('#font-picker');
	const presetRoot = must<HTMLElement>('#preset-picker');
	const modeRoot = must<HTMLElement>('#mode-picker');
	const onceCb = must<HTMLInputElement>('#once-cb');
	const fpsIn = must<HTMLInputElement>('#fps-in');
	const fpsVal = must<HTMLElement>('#fps-val');
	const lsIn = must<HTMLInputElement>('#ls-in');
	const lsVal = must<HTMLElement>('#ls-val');
	const padIn = must<HTMLInputElement>('#pad-in');
	const padVal = must<HTMLElement>('#pad-val');
	const mlIn = must<HTMLInputElement>('#ml-in');
	const bgIn = must<HTMLSelectElement>('#bg-in');
	const curlOut = must<HTMLElement>('#curl-cmd');
	const termCmd = must<HTMLElement>('#term-cmd');
	const copyBtn = must<HTMLButtonElement>('#copy-btn');
	const log = must<HTMLElement>('#log');

	mountBlockCaret(textIn);

	if (!matchMedia('(pointer: coarse)').matches) {
		textIn.focus();
		textIn.setSelectionRange(textIn.value.length, textIn.value.length);
	}

	let wasm;
	try {
		wasm = await loadWasm(WASM_URL);
	} catch (e) {
		frame.classList.remove('loading');
		frame.parentElement?.removeAttribute('aria-busy');
		frame.textContent =
			`playground unavailable (${String(e)})\n` + `try: curl shout.sh/rainbow/HELLO`;
		return;
	}

	frame.classList.remove('loading');
	frame.parentElement?.removeAttribute('aria-busy');
	const preview = new Preview({ wasm, target: frame });

	const renderCurl = mountCurlSnippet({
		display: curlOut,
		button: copyBtn,
		log,
	});

	const push = (state: UrlState): void => {
		const cfg: PlaygroundCfg = {
			text: state.text || 'hello|world',
			font: state.font,
			mode: state.mode,
			color: state.color,
			preset: state.preset,
			letterSpacing: state.letterSpacing,
			maxLength: state.maxLength,
			padding: state.padding,
			background: state.background,
		};
		preview.update(cfg, { fps: state.fps, once: state.once });
		// cfonts' BG SGR is stripped by the cell pipeline, so mirror the
		// selected background onto the frame container ourselves.
		frame.style.background = BG_CSS[state.background] ?? '';
		renderCurl(state);
		// Mirror the curl command inside the fake prompt — sells the terminal
		// metaphor, and matches the copy-snippet below verbatim.
		termCmd.textContent = buildCurl(state);
	};

	mountFontPicker(fontRoot, 'block', (font: FontName) => {
		shouter.setFont(font);
	});
	const presetPicker = mountPresetPicker(presetRoot, '', (preset: PresetName) => {
		shouter.setPreset(preset);
	});
	const controls = mountControls({
		modeRoot,
		onceCheckbox: onceCb,
		fpsInput: fpsIn,
		fpsValue: fpsVal,
		onModeChange: (mode: Mode) => {
			shouter.setMode(mode);
			// Rainbow/fire override preset at render time; grey out the picker
			// so it's visually clear the palette isn't doing anything.
			presetPicker.setDisabled(mode !== 'solid');
		},
		onOnceChange: (once) => {
			shouter.setOnce(once);
		},
		onFpsChange: (fps) => shouter.setFps(fps),
	});

	const advanced = mountAdvanced({
		letterSpacingInput: lsIn,
		letterSpacingValue: lsVal,
		paddingInput: padIn,
		paddingValue: padVal,
		maxLengthInput: mlIn,
		backgroundSelect: bgIn,
		onChange: (adv) => shouter.setAdvanced(adv),
	});

	// Last, because it starts from the values the controls already hold. The
	// callbacks above only run on user events, after this.
	const shouter = mountShouter({
		input: textIn,
		initial: {
			font: 'block',
			mode: 'solid',
			color: '',
			preset: '',
			...controls,
			...advanced,
		},
		onChange: push,
	});
}

function must<T extends HTMLElement>(sel: string): T {
	const el = document.querySelector<T>(sel);
	if (!el) throw new Error(`missing element: ${sel}`);
	return el;
}

void main();
