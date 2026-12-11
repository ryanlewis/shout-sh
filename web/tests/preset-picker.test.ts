import { describe, it, expect, vi, afterEach } from 'vitest';
import { mountPresetPicker, PRESETS, type PresetName } from '../src/ui/PresetPicker.js';

function mount(initial: PresetName = '') {
	const root = document.createElement('div');
	document.body.appendChild(root);
	const onChange = vi.fn();
	const handle = mountPresetPicker(root, initial, onChange);
	const buttons = Array.from(root.querySelectorAll('button'));
	const chip = (name: string): HTMLButtonElement => {
		const btn = root.querySelector<HTMLButtonElement>(`button[data-preset="${name}"]`);
		if (!btn) throw new Error(`no chip ${name}`);
		return btn;
	};
	const checked = () =>
		buttons
			.filter((b) => b.getAttribute('aria-checked') === 'true')
			.map((b) => b.dataset.preset);
	const tabbable = () =>
		buttons.filter((b) => b.getAttribute('tabindex') === '0').map((b) => b.dataset.preset);
	return { root, onChange, handle, buttons, chip, checked, tabbable };
}

const key = (btn: HTMLElement, k: string): KeyboardEvent => {
	const e = new KeyboardEvent('keydown', { key: k, cancelable: true });
	btn.dispatchEvent(e);
	return e;
};

describe('PresetPicker', () => {
	afterEach(() => {
		document.body.innerHTML = '';
	});

	it('renders a "none" chip followed by one radio chip per preset', () => {
		const { buttons } = mount();
		expect(buttons.map((b) => b.textContent)).toEqual(['none', ...PRESETS]);
		expect(buttons.map((b) => b.dataset.preset)).toEqual(['', ...PRESETS]);
		for (const b of buttons) {
			expect(b.type).toBe('button');
			expect(b.getAttribute('role')).toBe('radio');
		}
	});

	it('replaces any existing children of the root', () => {
		const root = document.createElement('div');
		root.innerHTML = '<span>stale</span>';
		mountPresetPicker(root, '', vi.fn());
		expect(root.querySelector('span')).toBeNull();
	});

	it('marks the initial preset checked and makes it the only tab stop', () => {
		const { checked, tabbable, onChange } = mount('ocean');
		expect(checked()).toEqual(['ocean']);
		expect(tabbable()).toEqual(['ocean']);
		expect(onChange).not.toHaveBeenCalled();
	});

	it('falls back to the first chip as tab stop when the initial preset matches none', () => {
		const { checked, tabbable } = mount('nope' as PresetName);
		expect(checked()).toEqual([]);
		expect(tabbable()).toEqual(['']);
	});

	it('click selects a chip, moves the roving tabindex and fires onChange', () => {
		const { chip, checked, tabbable, onChange } = mount();
		chip('mint').click();
		expect(onChange).toHaveBeenCalledExactlyOnceWith('mint');
		expect(checked()).toEqual(['mint']);
		expect(tabbable()).toEqual(['mint']);
	});

	it('clicking the already-selected chip does not fire onChange', () => {
		const { chip, onChange } = mount('candy');
		chip('candy').click();
		expect(onChange).not.toHaveBeenCalled();
	});

	it.each([
		['ArrowRight', 'sunset', 'ocean'],
		['ArrowDown', 'sunset', 'ocean'],
		['ArrowLeft', 'sunset', ''],
		['ArrowUp', 'sunset', ''],
		['ArrowRight', 'ember', ''],
		['ArrowLeft', '', 'ember'],
		['Home', 'mono', ''],
		['End', 'mono', 'ember'],
	])('%s on %j focuses and selects %j', (k, from, to) => {
		const { chip, onChange } = mount(to === '' ? 'candy' : '');
		const e = key(chip(from), k);
		expect(e.defaultPrevented).toBe(true);
		expect(document.activeElement).toBe(chip(to));
		expect(onChange).toHaveBeenCalledExactlyOnceWith(to);
	});

	it.each(['Enter', ' '])('%j selects the focused chip', (k) => {
		const { chip, onChange } = mount();
		const e = key(chip('neon'), k);
		expect(e.defaultPrevented).toBe(true);
		expect(onChange).toHaveBeenCalledExactlyOnceWith('neon');
	});

	const MODS = ['altKey', 'ctrlKey', 'metaKey', 'shiftKey'] as const;

	it.each(
		['ArrowLeft', 'ArrowRight', 'Home', 'End'].flatMap((k) =>
			MODS.map((mod) => [k, mod] as const),
		),
	)('leaves modified %s alone (%s)', (k, mod) => {
		const { chip, checked, onChange } = mount();
		const before = checked();
		const e = new KeyboardEvent('keydown', { key: k, [mod]: true, cancelable: true });
		chip('mono').dispatchEvent(e);
		expect(e.defaultPrevented).toBe(false);
		expect(checked()).toEqual(before);
		expect(onChange).not.toHaveBeenCalled();
	});

	it.each(MODS)('modified Enter still selects the focused chip (%s)', (mod) => {
		const { chip, onChange } = mount();
		const e = new KeyboardEvent('keydown', { key: 'Enter', [mod]: true, cancelable: true });
		chip('mono').dispatchEvent(e);
		expect(e.defaultPrevented).toBe(true);
		expect(onChange).toHaveBeenCalledExactlyOnceWith('mono');
	});

	it('ignores unrelated keys', () => {
		const { chip, onChange } = mount();
		const e = key(chip('neon'), 'a');
		expect(e.defaultPrevented).toBe(false);
		expect(onChange).not.toHaveBeenCalled();
	});

	it('setDisabled(true) disables every chip and removes them from the tab order', () => {
		const { root, handle, buttons, tabbable } = mount();
		handle.setDisabled(true);
		expect(root.classList.contains('chips--disabled')).toBe(true);
		expect(root.getAttribute('aria-disabled')).toBe('true');
		expect(buttons.every((b) => b.disabled)).toBe(true);
		expect(tabbable()).toEqual([]);
	});

	it('setDisabled(false) falls back to the first chip when the initial preset matches none', () => {
		const { handle, tabbable } = mount('nope' as PresetName);
		handle.setDisabled(true);
		handle.setDisabled(false);
		expect(tabbable()).toEqual(['']);
	});

	it('setDisabled(false) restores the tab stop on the current selection', () => {
		const { root, handle, chip, buttons, tabbable } = mount();
		chip('matrix').click();
		handle.setDisabled(true);
		handle.setDisabled(false);
		expect(root.classList.contains('chips--disabled')).toBe(false);
		expect(root.getAttribute('aria-disabled')).toBe('false');
		expect(buttons.some((b) => b.disabled)).toBe(false);
		expect(tabbable()).toEqual(['matrix']);
	});
});
