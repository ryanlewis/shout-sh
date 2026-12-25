import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { buildPath, buildCurl, ROUTE_NAMES, type UrlState } from '../src/urls.js';

const base: UrlState = {
	text: 'HELLO',
	font: 'block',
	mode: 'solid',
	color: '',
	preset: '',
	once: false,
	fps: 10,
	letterSpacing: 1,
	maxLength: 0,
	padding: 2,
	background: '',
};

describe('buildPath', () => {
	it('plain text uses default font implicitly', () => {
		expect(buildPath({ ...base })).toBe('/HELLO');
	});

	it('non-default font becomes a directive', () => {
		expect(buildPath({ ...base, font: 'tiny' })).toBe('/tiny/HELLO');
	});

	it('rainbow + once compose into path directives', () => {
		expect(buildPath({ ...base, mode: 'rainbow', once: true })).toBe('/rainbow+once/HELLO');
	});

	it('fire + tiny orders directives font-first', () => {
		expect(buildPath({ ...base, font: 'tiny', mode: 'fire' })).toBe('/tiny+fire/HELLO');
	});

	it('spaces are encoded as +', () => {
		expect(buildPath({ ...base, text: 'hello big world' })).toBe('/hello+big+world');
	});

	it('special characters are percent-encoded', () => {
		expect(buildPath({ ...base, text: 'a/b?c' })).toBe('/a%2Fb%3Fc');
	});

	it('non-default fps adds a query param', () => {
		expect(buildPath({ ...base, mode: 'rainbow', fps: 20 })).toBe('/rainbow/HELLO?fps=20');
	});

	it('default fps is omitted', () => {
		expect(buildPath({ ...base, mode: 'rainbow', fps: 10 })).toBe('/rainbow/HELLO');
	});

	it('solid mode alone produces no directive segment', () => {
		expect(buildPath({ ...base, text: 'hi', mode: 'solid' })).toBe('/hi');
	});

	it('preset becomes a directive in solid mode', () => {
		expect(buildPath({ ...base, preset: 'sunset' })).toBe('/sunset/HELLO');
	});

	it('preset is suppressed when mode is rainbow', () => {
		// Rainbow overrides preset at render time; keep URL clean.
		expect(buildPath({ ...base, preset: 'sunset', mode: 'rainbow' })).toBe('/rainbow/HELLO');
	});

	it('preset wins over bare color in the URL', () => {
		expect(buildPath({ ...base, preset: 'ocean', color: 'red' })).toBe('/ocean/HELLO');
	});

	it('bare color becomes a directive in solid mode when no preset is set', () => {
		expect(buildPath({ ...base, color: 'red' })).toBe('/red/HELLO');
	});

	it('bare color is suppressed when mode is fire', () => {
		expect(buildPath({ ...base, color: 'red', mode: 'fire' })).toBe('/fire/HELLO');
	});

	it('empty font is treated like the default font', () => {
		expect(buildPath({ ...base, font: '' })).toBe('/HELLO');
	});

	it('empty text yields an empty path segment', () => {
		expect(buildPath({ ...base, text: '' })).toBe('/');
	});

	it('directives order is font, mode, palette, once', () => {
		expect(buildPath({ ...base, font: 'tiny', preset: 'mint', once: true })).toBe(
			'/tiny+mint+once/HELLO',
		);
	});

	it('non-default padding adds a query param', () => {
		expect(buildPath({ ...base, padding: 0 })).toBe('/HELLO?padding=0');
	});

	it('positive maxLength adds a query param', () => {
		expect(buildPath({ ...base, maxLength: 1 })).toBe('/HELLO?maxlength=1');
	});

	it('background adds a query param', () => {
		expect(buildPath({ ...base, background: 'blue' })).toBe('/HELLO?bg=blue');
	});

	it('query params keep a fixed order: fps, spacing, padding, maxlength, bg', () => {
		expect(
			buildPath({
				...base,
				background: 'red',
				maxLength: 5,
				padding: 4,
				letterSpacing: 3,
				fps: 2,
			}),
		).toBe('/HELLO?fps=2&spacing=3&padding=4&maxlength=5&bg=red');
	});

	it.each(['fonts', 'presets', 'health', 'favicon.ico', 'favicon.svg', 'og.png'])(
		'names the default font when the text is the route name %s',
		(text) => {
			expect(buildPath({ ...base, text })).toBe(`/block/${text}`);
			expect(buildPath({ ...base, text, padding: 0 })).toBe(`/block/${text}?padding=0`);
			expect(buildPath({ ...base, text, font: 'tiny' })).toBe(`/tiny/${text}`);
		},
	);

	it.each([
		// curl gets a banner here; only browsers get the page.
		['about', '/about'],
		['privacy', '/privacy'],
		// Routes match the encoded path, case-sensitively.
		['fonts/x', '/fonts%2Fx'],
		['Fonts', '/Fonts'],
		['fonts ', '/fonts+'],
	])('leaves %j alone, as it is not a route for curl', (text, path) => {
		expect(buildPath({ ...base, text })).toBe(path);
	});

	it('ROUTE_NAMES matches the single-segment routes in the Worker', () => {
		const app = readFileSync(
			resolve(import.meta.dirname, '../../shout-worker/src/app.rs'),
			'utf8',
		);
		const body = /^fn named_route\([\s\S]*?^}/m.exec(app)?.[0] ?? '';
		// "/fonts" counts; "/", "/fonts/" and "/fonts/{name}" do not.
		const names = Array.from(body.matchAll(/"\/([^"/]+)"/g), (m) => m[1]);
		expect([...ROUTE_NAMES].sort()).toEqual([...new Set(names)].sort());
	});
});

describe('buildCurl', () => {
	it('renders the canonical curl command for animated state', () => {
		const s: UrlState = { ...base, mode: 'rainbow' };
		expect(buildCurl(s)).toBe('curl shout.sh/rainbow/HELLO');
	});

	it('renders the canonical curl command for once state', () => {
		const s: UrlState = { ...base, mode: 'rainbow', once: true };
		expect(buildCurl(s)).toBe('curl shout.sh/rainbow+once/HELLO');
	});

	it('quotes the URL when a single query param is present (zsh ? glob)', () => {
		const s: UrlState = { ...base, mode: 'rainbow', fps: 20 };
		expect(buildCurl(s)).toBe(`curl 'shout.sh/rainbow/HELLO?fps=20'`);
	});

	it('quotes the URL when multiple query params are present (& backgrounds)', () => {
		const s: UrlState = { ...base, mode: 'rainbow', fps: 20, letterSpacing: 0 };
		expect(buildCurl(s)).toBe(`curl 'shout.sh/rainbow/HELLO?fps=20&spacing=0'`);
	});

	it('leaves plain URLs unquoted', () => {
		expect(buildCurl({ ...base })).toBe('curl shout.sh/HELLO');
	});

	it.each([
		['*', `curl 'shout.sh/*'`],
		['(hi)', `curl 'shout.sh/(hi)'`],
		['wow!!', `curl 'shout.sh/wow!!'`],
		["it's", `curl 'shout.sh/it'\\''s'`],
	])('quotes the URL for %j, as encodeURIComponent leaves shell metachars', (text, curl) => {
		expect(buildCurl({ ...base, text })).toBe(curl);
	});

	it("escapes single quotes in the text using '\\''", () => {
		// encodeURIComponent leaves `'` as-is, so it survives into the URL and
		// would break a naive `'…'` wrapper. Regression for "hello|world'''".
		expect(buildCurl({ ...base, text: "hello|world'''", fps: 24 })).toBe(
			`curl 'shout.sh/hello%7Cworld'\\'''\\'''\\''?fps=24'`,
		);
	});
});
