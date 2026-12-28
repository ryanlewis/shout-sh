import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { mountBlockCaret } from '../src/ui/BlockCaret.js';

// happy-dom has no layout, so stub the rects the caret maths reads: the input
// sits at (30, 5) inside a parent at (10, 1), and the hidden measuring span is
// 8px per character.
function stubLayout(input: HTMLInputElement, parent: HTMLElement): void {
	vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
		this: HTMLElement,
	) {
		if (this === input) return new DOMRect(30, 5, 200, 20);
		if (this === parent) return new DOMRect(10, 1, 300, 40);
		return new DOMRect(0, 0, (this.textContent ?? '').length * 8, 20);
	});
}

function setup(value = 'abcdef') {
	const parent = document.createElement('div');
	const input = document.createElement('input');
	input.value = value;
	parent.appendChild(input);
	document.body.appendChild(parent);
	stubLayout(input, parent);
	return { parent, input };
}

const caretOf = (parent: HTMLElement): HTMLElement => {
	const caret = parent.querySelector<HTMLElement>('.block-caret');
	if (!caret) throw new Error('no caret');
	return caret;
};

describe('BlockCaret', () => {
	let rafs: FrameRequestCallback[];

	beforeEach(() => {
		rafs = [];
		vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => rafs.push(cb));
	});

	afterEach(() => {
		vi.restoreAllMocks();
		vi.unstubAllGlobals();
		document.body.innerHTML = '';
	});

	const flushRaf = (): void => {
		for (const cb of rafs.splice(0)) cb(0);
	};

	it('does nothing for an input without a parent', () => {
		const input = document.createElement('input');
		mountBlockCaret(input);
		expect(document.body.children.length).toBe(0);
	});

	it('adds an aria-hidden caret to the parent and a hidden measuring span to the body', () => {
		const { parent, input } = setup();
		mountBlockCaret(input);
		const caret = caretOf(parent);
		expect(caret.tagName).toBe('SPAN');
		expect(caret.getAttribute('aria-hidden')).toBe('true');
		const measure = document.body.lastElementChild as HTMLElement;
		expect(measure).not.toBe(parent);
		expect(measure.style.visibility).toBe('hidden');
		expect(measure.style.whiteSpace).toBe('pre');
	});

	it('positions the caret at the selection end on mount', () => {
		const { parent, input } = setup();
		input.setSelectionRange(2, 2);
		mountBlockCaret(input);
		const caret = caretOf(parent);
		expect(caret.style.left).toBe('36px'); // 30 - 10 + 2 chars * 8
		expect(caret.style.top).toBe('4px');
		expect(caret.style.height).toBe('20px');
	});

	it('is shown at mount only when the input already has focus', () => {
		const a = setup();
		mountBlockCaret(a.input);
		expect(caretOf(a.parent).classList.contains('on')).toBe(false);

		const b = setup();
		b.input.focus();
		mountBlockCaret(b.input);
		expect(caretOf(b.parent).classList.contains('on')).toBe(true);
	});

	it('focus shows the caret and blur hides it', () => {
		const { parent, input } = setup();
		mountBlockCaret(input);
		input.dispatchEvent(new Event('focus'));
		expect(caretOf(parent).classList.contains('on')).toBe(true);
		input.dispatchEvent(new Event('blur'));
		expect(caretOf(parent).classList.contains('on')).toBe(false);
	});

	// 50 chars are 400px of text in a 200px box that starts 20px into the parent.
	it.each([
		{ at: 50, scrollLeft: 200, left: '220px', visibility: '' },
		{ at: 25, scrollLeft: 200, left: '20px', visibility: '' },
		{ at: 24, scrollLeft: 200, left: '12px', visibility: 'hidden' },
		{ at: 50, scrollLeft: 0, left: '420px', visibility: 'hidden' },
	])(
		'follows scrolled text and hides outside the box: char $at, scrolled $scrollLeft',
		({ at, scrollLeft, left, visibility }) => {
			const { parent, input } = setup('x'.repeat(50));
			mountBlockCaret(input);
			input.setSelectionRange(at, at);
			input.scrollLeft = scrollLeft;
			rafs.length = 0;
			input.dispatchEvent(new Event('scroll'));
			flushRaf();
			expect(caretOf(parent).style.left).toBe(left);
			expect(caretOf(parent).style.visibility).toBe(visibility);
		},
	);

	it.each(['input', 'keyup', 'keydown', 'click', 'focus', 'select', 'scroll'])(
		'%s schedules a reposition on the next animation frame',
		(ev) => {
			const { parent, input } = setup();
			input.setSelectionRange(0, 0);
			mountBlockCaret(input);
			input.setSelectionRange(4, 4);
			// happy-dom's setSelectionRange fires its own 'select'; drop that
			// frame so only the event under test can schedule one.
			rafs.length = 0;
			input.dispatchEvent(new Event(ev));
			expect(rafs).toHaveLength(1);
			expect(caretOf(parent).style.left).toBe('20px');
			flushRaf();
			expect(caretOf(parent).style.left).toBe('52px');
		},
	);

	it('selectionchange repositions only while the input is focused', () => {
		const { parent, input } = setup();
		input.setSelectionRange(0, 0);
		mountBlockCaret(input);
		rafs.length = 0;

		document.dispatchEvent(new Event('selectionchange'));
		expect(rafs).toHaveLength(0);

		input.focus();
		input.setSelectionRange(1, 1);
		rafs.length = 0;
		document.dispatchEvent(new Event('selectionchange'));
		expect(rafs).toHaveLength(1);
		flushRaf();
		expect(caretOf(parent).style.left).toBe('28px');
	});

	it('window resize repositions synchronously', () => {
		const { parent, input } = setup();
		input.setSelectionRange(0, 0);
		mountBlockCaret(input);
		input.setSelectionRange(3, 3);
		window.dispatchEvent(new Event('resize'));
		expect(caretOf(parent).style.left).toBe('44px');
	});
});
