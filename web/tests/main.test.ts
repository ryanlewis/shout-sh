import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import type { Wasm } from '../src/wasm.js';

// main.ts boots on import, so each test loads the real index.html body,
// stubs the one external seam (loadWasm) and imports a fresh copy.
const { loadWasm } = vi.hoisted(() => ({ loadWasm: vi.fn<(url: string) => Promise<Wasm>>() }));
vi.mock('../src/wasm.js', () => ({ loadWasm }));

const html = readFileSync(resolve(import.meta.dirname, '../index.html'), 'utf8');
const body = (/<body>([\s\S]*)<\/body>/.exec(html)?.[1] ?? '').replace(
	/<script[\s\S]*?<\/script>/g,
	'',
);

const $ = <T extends HTMLElement = HTMLElement>(sel: string): T => {
	const el = document.querySelector<T>(sel);
	if (!el) throw new Error(`missing ${sel}`);
	return el;
};

const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));

function fakeWasm() {
	return {
		renderOnce: vi.fn(() => '<b>once</b>'),
		renderFrame: vi.fn(() => '<b>frame</b>'),
	};
}

async function boot(opts: { coarse?: boolean; wasm?: Wasm | Error } = {}) {
	const wasm = opts.wasm ?? fakeWasm();
	if (wasm instanceof Error) loadWasm.mockRejectedValue(wasm);
	else loadWasm.mockResolvedValue(wasm);
	vi.stubGlobal('matchMedia', (q: string) => ({
		matches: q === '(pointer: coarse)' && !!opts.coarse,
	}));
	vi.resetModules();
	await import('../src/main.js');
	await settle();
	return wasm;
}

describe('main', () => {
	beforeEach(() => {
		document.body.innerHTML = body;
		vi.stubGlobal('__WASM_URL__', '/_app/test.wasm');
		// Keep animated previews from looping across tests.
		vi.stubGlobal(
			'requestAnimationFrame',
			vi.fn(() => 1),
		);
		vi.stubGlobal('cancelAnimationFrame', vi.fn());
		// Each boot re-imports main.ts, whose BlockCaret hangs listeners on
		// document and window; record them so afterEach can take them down.
		vi.spyOn(document, 'addEventListener');
		vi.spyOn(window, 'addEventListener');
	});

	afterEach(() => {
		for (const target of [document, window]) {
			for (const args of vi.mocked(target.addEventListener).mock.calls) {
				const [type, listener, options] = args;
				target.removeEventListener(type, listener, options);
			}
		}
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
		vi.useRealTimers();
		loadWasm.mockReset();
		document.body.innerHTML = '';
	});

	it('shows a fallback message and clears aria-busy when the wasm fails to load', async () => {
		await boot({ wasm: new Error('boom') });
		expect(loadWasm).toHaveBeenCalledExactlyOnceWith('/_app/test.wasm');
		const frame = $('#frame');
		expect(frame.classList.contains('loading')).toBe(false);
		expect(frame.textContent).toBe(
			'playground unavailable (Error: boom)\ntry: curl shout.sh/rainbow/HELLO',
		);
		expect(frame.parentElement?.hasAttribute('aria-busy')).toBe(false);
		expect($('#font-picker').children).toHaveLength(0);
	});

	it('paints the initial state once the wasm loads', async () => {
		const wasm = (await boot()) as ReturnType<typeof fakeWasm>;
		const frame = $('#frame');
		expect(frame.classList.contains('loading')).toBe(false);
		expect(frame.parentElement?.hasAttribute('aria-busy')).toBe(false);
		expect(wasm.renderOnce).toHaveBeenCalledExactlyOnceWith({
			text: 'hello|world',
			font: 'block',
			mode: 'solid',
			color: '',
			preset: '',
			letterSpacing: 1,
			maxLength: 0,
			padding: 2,
			background: '',
		});
		expect(frame.innerHTML).toBe('<b>once</b>');
		expect(frame.style.background).toBe('transparent');
		expect($('#term-cmd').textContent).toBe('curl shout.sh/hello%7Cworld');
		expect($('#curl-cmd').textContent).toBe('curl shout.sh/hello%7Cworld');
		expect($('#font-picker').querySelectorAll('button')).toHaveLength(13);
		expect($('#preset-picker').querySelectorAll('button')).toHaveLength(9);
		expect(document.querySelector('.block-caret')).not.toBeNull();
	});

	// A browser can restore form values on reload, and the controls can be
	// used while the wasm is still loading. No event reaches the page for either.
	it('starts from the values the controls already hold', async () => {
		$<HTMLInputElement>('#once-cb').checked = true;
		$<HTMLInputElement>('#fps-in').value = '20';
		$<HTMLInputElement>('#ls-in').value = '4';
		$<HTMLInputElement>('#pad-in').value = '7';
		$<HTMLInputElement>('#ml-in').value = '999';
		$<HTMLSelectElement>('#bg-in').value = 'blue';
		const wasm = (await boot()) as ReturnType<typeof fakeWasm>;

		expect(wasm.renderOnce).toHaveBeenCalledExactlyOnceWith(
			expect.objectContaining({
				letterSpacing: 4,
				maxLength: 200, // typed past the input's max
				padding: 7,
				background: 'blue',
			}),
		);
		expect($('#frame').style.background).toBe('#0000aa');
		expect($('#term-cmd').textContent).toBe(
			`curl 'shout.sh/once/hello%7Cworld?fps=20&spacing=4&padding=7&maxlength=200&bg=blue'`,
		);
		expect($('.check__box').textContent).toBe('[x]');
		expect($('#fps-val').textContent).toBe('20');
		expect($('#ls-val').textContent).toBe('4');
		expect($('#pad-val').textContent).toBe('7');
	});

	it('focuses the text input with the cursor at the end on fine pointers', async () => {
		await boot({ coarse: false });
		const input = $<HTMLInputElement>('#text-in');
		expect(document.activeElement).toBe(input);
		expect(input.selectionStart).toBe(input.value.length);
	});

	it('leaves focus alone on coarse pointers', async () => {
		await boot({ coarse: true });
		expect(document.activeElement).not.toBe($('#text-in'));
	});

	it('font and palette pickers update the curl command', async () => {
		await boot();
		$('[data-font="tiny"]').click();
		expect($('#term-cmd').textContent).toBe('curl shout.sh/tiny/hello%7Cworld');
		$('[data-preset="ocean"]').click();
		expect($('#term-cmd').textContent).toBe('curl shout.sh/tiny+ocean/hello%7Cworld');
	});

	it('non-solid modes disable the palette picker and start animating', async () => {
		const wasm = (await boot()) as ReturnType<typeof fakeWasm>;
		const presets = $('#preset-picker');

		const raf = vi.mocked(requestAnimationFrame);
		raf.mockClear(); // boot already queued frames for the caret
		$('[data-mode="fire"]').click();
		expect(presets.classList.contains('chips--disabled')).toBe(true);
		expect($('#term-cmd').textContent).toBe('curl shout.sh/fire/hello%7Cworld');
		expect(raf).toHaveBeenCalledTimes(1);
		raf.mock.calls[0]?.[0](0);
		expect(wasm.renderFrame).toHaveBeenCalledOnce();
		expect($('#frame').innerHTML).toBe('<b>frame</b>');

		$('[data-mode="solid"]').click();
		expect(presets.classList.contains('chips--disabled')).toBe(false);
		expect(wasm.renderOnce).toHaveBeenCalledTimes(2);
	});

	it('once and fps controls reach the curl command', async () => {
		await boot();
		$('[data-mode="rainbow"]').click();
		const once = $<HTMLInputElement>('#once-cb');
		once.checked = true;
		once.dispatchEvent(new Event('change'));
		expect($('#term-cmd').textContent).toBe('curl shout.sh/rainbow+once/hello%7Cworld');

		const fps = $<HTMLInputElement>('#fps-in');
		fps.value = '20';
		fps.dispatchEvent(new Event('input'));
		expect($('#fps-val').textContent).toBe('20');
		expect($('#term-cmd').textContent).toBe(
			`curl 'shout.sh/rainbow+once/hello%7Cworld?fps=20'`,
		);
	});

	it.each([
		['#ls-in', '3', 'spacing=3', '#ls-val'],
		['#pad-in', '0', 'padding=0', '#pad-val'],
		['#ml-in', '5', 'maxlength=5', null],
	])('%s reaches the curl command', async (sel, value, param, label) => {
		await boot();
		const input = $<HTMLInputElement>(sel);
		input.value = value;
		input.dispatchEvent(new Event('input'));
		expect($('#term-cmd').textContent).toBe(`curl 'shout.sh/hello%7Cworld?${param}'`);
		if (label) expect($(label).textContent).toBe(value);
	});

	it('background choice tints the frame and lands in the URL', async () => {
		await boot();
		const bg = $<HTMLSelectElement>('#bg-in');
		bg.value = 'red';
		bg.dispatchEvent(new Event('change'));
		expect($('#frame').style.background).toBe('#aa0000');
		expect($('#term-cmd').textContent).toBe(`curl 'shout.sh/hello%7Cworld?bg=red'`);
	});

	// Pins current behaviour: the preview falls back to 'hello|world' while the
	// curl line shows an empty path, so the two disagree.
	it('empty text renders the placeholder but the URL path stays empty', async () => {
		const wasm = (await boot()) as ReturnType<typeof fakeWasm>;
		vi.useFakeTimers();
		const input = $<HTMLInputElement>('#text-in');
		input.value = '';
		input.dispatchEvent(new Event('input'));
		vi.advanceTimersByTime(150);
		expect(wasm.renderOnce).toHaveBeenLastCalledWith(
			expect.objectContaining({ text: 'hello|world' }),
		);
		expect($('#term-cmd').textContent).toBe('curl shout.sh/');
	});
});
