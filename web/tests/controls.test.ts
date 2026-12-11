import { describe, it, expect, vi, afterEach } from 'vitest';
import { mountControls } from '../src/ui/Controls.js';

// Mirrors the mode radiogroup in index.html.
const MODES = ['solid', 'rainbow', 'fire'] as const;

function mount(checked: string | null = 'solid') {
	const modeRoot = document.createElement('div');
	modeRoot.setAttribute('role', 'radiogroup');
	for (const mode of MODES) {
		const btn = document.createElement('button');
		btn.type = 'button';
		btn.setAttribute('role', 'radio');
		btn.dataset.mode = mode;
		if (mode === checked) btn.setAttribute('aria-checked', 'true');
		btn.textContent = mode;
		modeRoot.appendChild(btn);
	}
	const opt = document.createElement('div');
	opt.className = 'opt';
	opt.innerHTML = '<input type="checkbox" /><span class="check__box">[ ]</span>';
	const fpsInput = document.createElement('input');
	const fpsValue = document.createElement('span');
	document.body.append(modeRoot, opt);
	const onceCheckbox = opt.querySelector('input') as HTMLInputElement;
	const onModeChange = vi.fn();
	const onOnceChange = vi.fn();
	const onFpsChange = vi.fn();
	mountControls({
		modeRoot,
		onceCheckbox,
		fpsInput,
		fpsValue,
		onModeChange,
		onOnceChange,
		onFpsChange,
	});
	const btn = (mode: string): HTMLButtonElement => {
		const b = modeRoot.querySelector<HTMLButtonElement>(`button[data-mode="${mode}"]`);
		if (!b) throw new Error(`no button ${mode}`);
		return b;
	};
	const buttons = MODES.map(btn);
	const checkedModes = () =>
		buttons.filter((b) => b.getAttribute('aria-checked') === 'true').map((b) => b.dataset.mode);
	const tabbable = () =>
		buttons.filter((b) => b.getAttribute('tabindex') === '0').map((b) => b.dataset.mode);
	return {
		btn,
		checkedModes,
		tabbable,
		onceCheckbox,
		opt,
		fpsInput,
		fpsValue,
		onModeChange,
		onOnceChange,
		onFpsChange,
	};
}

const key = (el: HTMLElement, k: string): KeyboardEvent => {
	const e = new KeyboardEvent('keydown', { key: k, cancelable: true });
	el.dispatchEvent(e);
	return e;
};

describe('Controls', () => {
	afterEach(() => {
		document.body.innerHTML = '';
	});

	it('click checks the mode and fires onModeChange', () => {
		const { btn, checkedModes, onModeChange } = mount();
		btn('fire').click();
		expect(checkedModes()).toEqual(['fire']);
		expect(onModeChange).toHaveBeenCalledExactlyOnceWith('fire');
	});

	it('makes the checked mode the only tab stop', () => {
		const { tabbable } = mount('rainbow');
		expect(tabbable()).toEqual(['rainbow']);
	});

	it('falls back to the first mode as tab stop when none is checked', () => {
		const { tabbable } = mount(null);
		expect(tabbable()).toEqual(['solid']);
	});

	it('click moves the tab stop to the clicked mode', () => {
		const { btn, tabbable } = mount();
		btn('rainbow').click();
		expect(tabbable()).toEqual(['rainbow']);
	});

	it.each([
		['ArrowRight', 'solid', 'rainbow'],
		['ArrowDown', 'solid', 'rainbow'],
		['ArrowLeft', 'rainbow', 'solid'],
		['ArrowUp', 'rainbow', 'solid'],
		['ArrowRight', 'fire', 'solid'],
		['ArrowLeft', 'solid', 'fire'],
		['Home', 'fire', 'solid'],
		['End', 'solid', 'fire'],
	])('%s on %j focuses and selects %j', (k, from, to) => {
		const { btn, checkedModes, tabbable, onModeChange } = mount(from);
		const e = key(btn(from), k);
		expect(e.defaultPrevented).toBe(true);
		expect(document.activeElement).toBe(btn(to));
		expect(checkedModes()).toEqual([to]);
		expect(tabbable()).toEqual([to]);
		expect(onModeChange).toHaveBeenCalledExactlyOnceWith(to);
	});

	it.each(['altKey', 'ctrlKey', 'metaKey', 'shiftKey'] as const)(
		'leaves modified arrows alone (%s)',
		(mod) => {
			const { btn, checkedModes, onModeChange } = mount();
			const e = new KeyboardEvent('keydown', {
				key: 'ArrowRight',
				[mod]: true,
				cancelable: true,
			});
			btn('solid').dispatchEvent(e);
			expect(e.defaultPrevented).toBe(false);
			expect(checkedModes()).toEqual(['solid']);
			expect(onModeChange).not.toHaveBeenCalled();
		},
	);

	it.each([
		['Home', 'solid'],
		['End', 'fire'],
	])('%s on the already-checked %j does not fire onModeChange', (k, mode) => {
		const { btn, onModeChange } = mount(mode);
		key(btn(mode), k);
		expect(onModeChange).not.toHaveBeenCalled();
	});

	it('clicking the checked mode does not fire onModeChange', () => {
		const { btn, onModeChange } = mount('rainbow');
		btn('rainbow').click();
		expect(onModeChange).not.toHaveBeenCalled();
	});

	it('ignores unrelated keys', () => {
		const { btn, onModeChange } = mount();
		const e = key(btn('solid'), 'a');
		expect(e.defaultPrevented).toBe(false);
		expect(onModeChange).not.toHaveBeenCalled();
	});

	it('once checkbox toggles its [x] marker and fires onOnceChange', () => {
		const { onceCheckbox, opt, onOnceChange } = mount();
		onceCheckbox.checked = true;
		onceCheckbox.dispatchEvent(new Event('change'));
		expect(opt.querySelector('.check__box')?.textContent).toBe('[x]');
		expect(onOnceChange).toHaveBeenLastCalledWith(true);
		onceCheckbox.checked = false;
		onceCheckbox.dispatchEvent(new Event('change'));
		expect(opt.querySelector('.check__box')?.textContent).toBe('[ ]');
		expect(onOnceChange).toHaveBeenLastCalledWith(false);
	});

	it('fps slider mirrors its value and fires onFpsChange', () => {
		const { fpsInput, fpsValue, onFpsChange } = mount();
		fpsInput.value = '24';
		fpsInput.dispatchEvent(new Event('input'));
		expect(fpsValue.textContent).toBe('24');
		expect(onFpsChange).toHaveBeenCalledExactlyOnceWith(24);
	});
});
