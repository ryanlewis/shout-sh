// Roving-tabindex radio group (WAI-ARIA radio group pattern) over a fixed
// list of buttons: one tab stop, on the checked button or the first; arrows
// wrap, Home/End jump, and each move also selects. Navigation keys held with
// a modifier are left to the browser (e.g. Alt+Left = Back).

export interface RovingRadioOpts {
	buttons: readonly HTMLButtonElement[];
	/** Index of the initially checked button, or -1 for none. */
	checked: number;
	/** Called with the new index whenever the selection changes. */
	onSelect: (idx: number) => void;
	/** Also select on Enter/Space keydown, instead of leaving them to the native click. */
	selectOnEnterSpace?: boolean;
	/** Buttons for which this returns false are never selected (focus still moves). */
	isSelectable?: (idx: number) => boolean;
}

export interface RovingRadio {
	/** Index of the checked button, or -1 for none. */
	checked(): number;
}

export function mountRovingRadio(opts: RovingRadioOpts): RovingRadio {
	const { buttons } = opts;
	const last = buttons.length - 1;
	let current = opts.checked;

	const select = (idx: number): void => {
		if (idx === current || opts.isSelectable?.(idx) === false) return;
		current = idx;
		buttons.forEach((btn, i) => {
			btn.setAttribute('aria-checked', String(i === idx));
			btn.setAttribute('tabindex', i === idx ? '0' : '-1');
		});
		opts.onSelect(idx);
	};

	const onKey = (e: KeyboardEvent, idx: number): void => {
		if (opts.selectOnEnterSpace && (e.key === 'Enter' || e.key === ' ')) {
			e.preventDefault();
			select(idx);
			return;
		}
		if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
		let next: number;
		if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = idx === last ? 0 : idx + 1;
		else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') next = idx === 0 ? last : idx - 1;
		else if (e.key === 'Home') next = 0;
		else if (e.key === 'End') next = last;
		else return;
		e.preventDefault();
		buttons[next]?.focus();
		select(next);
	};

	const tabStop = Math.max(0, current);
	buttons.forEach((btn, idx) => {
		btn.setAttribute('aria-checked', String(idx === current));
		btn.setAttribute('tabindex', idx === tabStop ? '0' : '-1');
		btn.addEventListener('click', () => select(idx));
		btn.addEventListener('keydown', (e) => onKey(e, idx));
	});

	return { checked: () => current };
}
