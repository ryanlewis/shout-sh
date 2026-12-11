import { describe, it, expect, vi, afterEach } from 'vitest';
import { mountFontPicker, FONTS, type FontName } from '../src/ui/FontPicker.js';

function mount(initial: FontName = 'block') {
	const root = document.createElement('div');
	document.body.appendChild(root);
	const onChange = vi.fn();
	mountFontPicker(root, initial, onChange);
	const buttons = Array.from(root.querySelectorAll('button'));
	const chip = (name: string): HTMLButtonElement => {
		const btn = root.querySelector<HTMLButtonElement>(`button[data-font="${name}"]`);
		if (!btn) throw new Error(`no chip ${name}`);
		return btn;
	};
	const checked = () =>
		buttons.filter((b) => b.getAttribute('aria-checked') === 'true').map((b) => b.dataset.font);
	const tabbable = () =>
		buttons.filter((b) => b.getAttribute('tabindex') === '0').map((b) => b.dataset.font);
	return { root, onChange, buttons, chip, checked, tabbable };
}

const key = (btn: HTMLElement, k: string): KeyboardEvent => {
	const e = new KeyboardEvent('keydown', { key: k, cancelable: true });
	btn.dispatchEvent(e);
	return e;
};

describe('FontPicker', () => {
	afterEach(() => {
		document.body.innerHTML = '';
	});

	it('renders one radio chip per font, in FONTS order', () => {
		const { buttons } = mount();
		expect(buttons.map((b) => b.textContent)).toEqual([...FONTS]);
		expect(buttons.map((b) => b.dataset.font)).toEqual([...FONTS]);
		for (const b of buttons) {
			expect(b.type).toBe('button');
			expect(b.getAttribute('role')).toBe('radio');
		}
	});

	it('replaces any existing children of the root', () => {
		const root = document.createElement('div');
		root.innerHTML = '<span>stale</span>';
		mountFontPicker(root, 'block', vi.fn());
		expect(root.querySelector('span')).toBeNull();
	});

	it('marks the initial font checked and makes it the only tab stop', () => {
		const { checked, tabbable, onChange } = mount('tiny');
		expect(checked()).toEqual(['tiny']);
		expect(tabbable()).toEqual(['tiny']);
		expect(onChange).not.toHaveBeenCalled();
	});

	it('falls back to the first chip as tab stop when the initial font matches none', () => {
		const { checked, tabbable } = mount('nope' as FontName);
		expect(checked()).toEqual([]);
		expect(tabbable()).toEqual(['block']);
	});

	it('click selects a chip, moves the roving tabindex and fires onChange', () => {
		const { chip, checked, tabbable, onChange } = mount();
		chip('3d').click();
		expect(onChange).toHaveBeenCalledExactlyOnceWith('3d');
		expect(checked()).toEqual(['3d']);
		expect(tabbable()).toEqual(['3d']);
	});

	it('clicking the already-selected chip does not fire onChange', () => {
		const { chip, onChange } = mount('grid');
		chip('grid').click();
		expect(onChange).not.toHaveBeenCalled();
	});

	it.each([
		['ArrowRight', 'block', 'slick'],
		['ArrowDown', 'block', 'slick'],
		['ArrowLeft', 'slick', 'block'],
		['ArrowUp', 'slick', 'block'],
		['ArrowRight', 'console', 'block'],
		['ArrowLeft', 'block', 'console'],
		['Home', 'shade', 'block'],
		['End', 'shade', 'console'],
	])('%s on %j focuses and selects %j', (k, from, to) => {
		const { chip, onChange } = mount(to === 'block' ? 'huge' : 'block');
		const e = key(chip(from), k);
		expect(e.defaultPrevented).toBe(true);
		expect(document.activeElement).toBe(chip(to));
		expect(onChange).toHaveBeenCalledExactlyOnceWith(to);
	});

	it.each(['Enter', ' '])('%j selects the focused chip', (k) => {
		const { chip, onChange } = mount();
		const e = key(chip('chrome'), k);
		expect(e.defaultPrevented).toBe(true);
		expect(onChange).toHaveBeenCalledExactlyOnceWith('chrome');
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
		chip('shade').dispatchEvent(e);
		expect(e.defaultPrevented).toBe(false);
		expect(checked()).toEqual(before);
		expect(onChange).not.toHaveBeenCalled();
	});

	it.each(MODS)('modified Enter still selects the focused chip (%s)', (mod) => {
		const { chip, onChange } = mount();
		const e = new KeyboardEvent('keydown', { key: 'Enter', [mod]: true, cancelable: true });
		chip('shade').dispatchEvent(e);
		expect(e.defaultPrevented).toBe(true);
		expect(onChange).toHaveBeenCalledExactlyOnceWith('shade');
	});

	it('ignores unrelated keys', () => {
		const { chip, onChange } = mount();
		const e = key(chip('chrome'), 'Tab');
		expect(e.defaultPrevented).toBe(false);
		expect(onChange).not.toHaveBeenCalled();
	});
});
