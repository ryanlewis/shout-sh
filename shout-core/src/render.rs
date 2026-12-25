// shout.sh — curl-friendly ANSI banner service
// Copyright (C) 2026 Ryan Lewis
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

use std::collections::HashMap;

use cfonts::chars::{
    get_first_char_position, get_letter_length, get_letter_space, get_longest_line_len,
    paint_letter,
};
use cfonts::color::{get_background_color, get_foreground_color, hex2rgb};
use cfonts::font::Font;
use cfonts::gradient::get_multiple_transition_colors;
use cfonts::{BgColors, Colors, Env, Options, Rgb};

use crate::fonts::{self, resolve};
use crate::parser::{Mode, RenderConfig};
use crate::presets;
use crate::sanitize::sanitize_ansi;
use crate::sgr::{self, Cell};
use crate::shader::{Filter, SLOT_SENTINELS, Shader};

#[derive(Debug, PartialEq, Eq)]
pub enum RenderError {
    UnknownFont,
    UnknownColor,
    UnknownPreset,
    EmptyText,
}

impl RenderError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::UnknownFont => "font not found. try `curl shout.sh/fonts`.",
            Self::UnknownColor => {
                "color not found. try `red`, `green`, `blue`, `yellow`, `cyan`, `magenta`, `white` or `gray`; all but `gray` also have a `*bright` variant, e.g. `redbright`."
            }
            Self::UnknownPreset => "preset not found. try `curl shout.sh/presets`.",
            Self::EmptyText => "nothing to shout about. type something.",
        }
    }
}

/// Foreground colour names. Every `*bright` variant but `graybright`, which
/// cfonts lacks.
const COLORS: [(&str, Colors); 15] = [
    ("red", Colors::Red),
    ("green", Colors::Green),
    ("blue", Colors::Blue),
    ("yellow", Colors::Yellow),
    ("cyan", Colors::Cyan),
    ("magenta", Colors::Magenta),
    ("white", Colors::White),
    ("gray", Colors::Gray),
    ("redbright", Colors::RedBright),
    ("greenbright", Colors::GreenBright),
    ("bluebright", Colors::BlueBright),
    ("yellowbright", Colors::YellowBright),
    ("cyanbright", Colors::CyanBright),
    ("magentabright", Colors::MagentaBright),
    ("whitebright", Colors::WhiteBright),
];

/// Background colour names: the foreground names, `black`, and `""` or
/// `transparent` for none.
const BG_COLORS: [(&str, BgColors); 18] = [
    ("", BgColors::Transparent),
    ("transparent", BgColors::Transparent),
    ("black", BgColors::Black),
    ("red", BgColors::Red),
    ("green", BgColors::Green),
    ("blue", BgColors::Blue),
    ("yellow", BgColors::Yellow),
    ("cyan", BgColors::Cyan),
    ("magenta", BgColors::Magenta),
    ("white", BgColors::White),
    ("gray", BgColors::Gray),
    ("redbright", BgColors::RedBright),
    ("greenbright", BgColors::GreenBright),
    ("bluebright", BgColors::BlueBright),
    ("yellowbright", BgColors::YellowBright),
    ("cyanbright", BgColors::CyanBright),
    ("magentabright", BgColors::MagentaBright),
    ("whitebright", BgColors::WhiteBright),
];

/// The value `name` maps to in `table`, matched exactly.
fn lookup<T: Clone>(table: &[(&str, T)], name: &str) -> Option<T> {
    table
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v.clone())
}

fn color_enum(name: &str) -> Option<Colors> {
    lookup(&COLORS, name)
}

pub fn is_color(name: &str) -> bool {
    color_enum(name).is_some()
}

fn bg_color_enum(name: &str) -> Option<BgColors> {
    lookup(&BG_COLORS, name)
}

pub fn is_bg_color(name: &str) -> bool {
    bg_color_enum(name).is_some()
}

/// For shader-driven modes: paint each of the font's slots with a distinct
/// sentinel RGB so the shader can see which slot a cell came from. For
/// single-slot fonts there's nothing to differentiate, so `fallback` is
/// used instead (typically `Colors::White` for rainbow).
fn apply_slot_sentinels(font_name: &str, opts: &mut Options, fallback: Colors) {
    let slots = fonts::color_count(font_name);
    if slots >= 2 {
        opts.colors = (0..slots)
            .map(|i| {
                let (r, g, b) = SLOT_SENTINELS[i.min(SLOT_SENTINELS.len() - 1)];
                Colors::Rgb(Rgb::Val(r, g, b))
            })
            .collect();
    } else {
        opts.colors = vec![fallback];
    }
}

fn hex_to_rgb(hex: &str) -> Rgb {
    let h = hex.trim_start_matches('#');
    let r = u8::from_str_radix(h.get(0..2).unwrap_or("00"), 16).unwrap_or(0);
    let g = u8::from_str_radix(h.get(2..4).unwrap_or("00"), 16).unwrap_or(0);
    let b = u8::from_str_radix(h.get(4..6).unwrap_or("00"), 16).unwrap_or(0);
    Rgb::Val(r, g, b)
}

/// Map a preset onto cfonts. Multi-slot fonts (3d, block, chrome, ...) get
/// one solid color per slot — matches `cfonts -c A,B` and keeps slot 1 and
/// slot 2 visually distinct. Single-slot fonts fall back to the transition
/// gradient so the palette still reads across the text.
fn apply_preset(font_name: &str, preset_name: &str, opts: &mut Options) -> Result<(), RenderError> {
    let preset = presets::resolve(preset_name).ok_or(RenderError::UnknownPreset)?;
    let slots = fonts::color_count(font_name);
    if slots >= 2 {
        let mut stops: Vec<&str> = preset.stops.iter().copied().take(slots).collect();
        while stops.len() < slots {
            stops.push(*stops.last().unwrap());
        }
        opts.colors = stops
            .into_iter()
            .map(|s| Colors::Rgb(hex_to_rgb(s)))
            .collect();
    } else {
        let mut stops: Vec<String> = preset.stops.iter().map(|s| (*s).into()).collect();
        if stops.len() < 2 {
            // transition_gradient expects at least 2 anchors.
            stops.push(stops[0].clone());
        }
        opts.gradient = stops;
        opts.transition_gradient = true;
    }
    Ok(())
}

/// The error `render_config` would return for `cfg`, found without
/// rendering. `render_raw` runs this first, so a caller that must decide
/// before rendering (the Worker's stream slot) agrees with the render.
pub fn check(cfg: &RenderConfig) -> Result<(), RenderError> {
    if cfg.text.is_empty() {
        return Err(RenderError::EmptyText);
    }
    if !fonts::is_font(&cfg.font) {
        return Err(RenderError::UnknownFont);
    }
    match cfg.mode {
        // A preset wins over a color. Solid with neither is white.
        None | Some(Mode::Solid) if !cfg.preset.is_empty() => {
            presets::resolve(&cfg.preset).ok_or(RenderError::UnknownPreset)?;
        }
        None | Some(Mode::Solid) if !cfg.color.is_empty() => {
            color_enum(&cfg.color).ok_or(RenderError::UnknownColor)?;
        }
        // The shaders pick the colors; a color or preset is ignored.
        None | Some(Mode::Solid | Mode::Rainbow | Mode::Fire) => {}
    }
    Ok(())
}

/// Raw cfonts render as String. For Rainbow mode, renders with a neutral
/// white base so the shader pipeline can recolor every non-space glyph.
fn render_raw(cfg: &RenderConfig) -> Result<String, RenderError> {
    check(cfg)?;

    let font = resolve(&cfg.font).ok_or(RenderError::UnknownFont)?;

    // cfonts' own `spaceless=false` hardcodes 2 blank rows above + below.
    // Always pass `spaceless=true` so we can add `cfg.padding` rows ourselves
    // — gives the caller a continuous 0..=MAX_PADDING knob.
    let mut opts = Options {
        text: cfg.text.clone(),
        font,
        letter_spacing: cfg.letter_spacing,
        max_length: cfg.max_length,
        spaceless: true,
        background: bg_color_enum(&cfg.background).unwrap_or(BgColors::Transparent),
        env: if cfg.browser { Env::Browser } else { Env::Cli },
        ..Options::default()
    };

    match cfg.mode {
        None => {
            if !cfg.preset.is_empty() {
                apply_preset(&cfg.font, &cfg.preset, &mut opts)?;
            } else if !cfg.color.is_empty() {
                opts.colors = vec![color_enum(&cfg.color).ok_or(RenderError::UnknownColor)?];
            }
        }
        Some(Mode::Solid) => {
            if !cfg.preset.is_empty() {
                apply_preset(&cfg.font, &cfg.preset, &mut opts)?;
            } else {
                let name = if cfg.color.is_empty() {
                    "white"
                } else {
                    cfg.color.as_str()
                };
                opts.colors = vec![color_enum(name).ok_or(RenderError::UnknownColor)?];
            }
        }
        Some(Mode::Rainbow) => {
            // Multi-slot fonts get per-slot sentinel colors so the shader can
            // differentiate front/shadow layers. Single-slot fonts fall back
            // to a neutral white base (shader recolors every non-space cell).
            // Borders emit bare and are picked up via `char != ' '`.
            apply_slot_sentinels(&cfg.font, &mut opts, Colors::White);
        }
        Some(Mode::Fire) => {
            // Same pattern as rainbow — multi-slot fonts get sentinels, so
            // the Fire shader can render slot 1+ as dim embers behind the
            // flame. Single-slot fonts use the legacy gradient path.
            if fonts::color_count(&cfg.font) >= 2 {
                apply_slot_sentinels(&cfg.font, &mut opts, Colors::White);
            } else {
                // Named-color gradients panic cfonts (see spike-findings); always pass hex.
                opts.gradient = vec!["#ff0000".into(), "#ff9900".into(), "#ffff00".into()];
                opts.transition_gradient = true;
            }
        }
    }

    if cfg.browser && opts.transition_gradient {
        fit_gradient_width(&mut opts);
    }
    let rows = if opts.transition_gradient {
        gradient_rows(&opts)
    } else {
        letter_rows(&opts, wrap_width(&opts.env))
    };
    let mut text = rows.join("\n");
    if cfg.browser {
        text = spans_to_sgr(&text);
    } else if opts.background != BgColors::Transparent {
        let (open, close) = get_background_color(&opts.background);
        text = format!("{open}\n{text}{close}");
    }
    // Belt-and-braces against a future cfonts regression emitting anything
    // beyond plain SGR.
    Ok(pad_vertically(&sanitize_ansi(&text), cfg.padding))
}

/// The columns cfonts wraps at: 80 for a client with no terminal, as in the
/// Worker, and its fixed limit in `Env::Browser`.
fn wrap_width(env: &Env) -> usize {
    match env {
        Env::Cli => 80,
        Env::Browser => 0xFFFF,
    }
}

/// Lay out and colour the letters of `opts.text` as cfonts' `render` does,
/// giving its rows before any gradient or background, wrapped at `width`
/// columns. `render` itself formats the whole output so far for a debug
/// message on every letter, even with debug off, so its time grows with the
/// square of the text.
fn letter_rows(opts: &Options, width: usize) -> Vec<String> {
    let font = cfonts::font::get(&cfonts::font::load_all_fonts(), opts);
    let (space, space_len) = letter_space(&font, opts);
    let space = paint_letter(&space, font.colors, opts);
    let buffer_len = get_letter_length(&font.buffer, font.lines, opts);

    let add_line = |rows: &mut Vec<String>| {
        rows.extend((0..opts.line_height).map(|_| String::new()));
        rows.extend_from_slice(&font.buffer);
    };
    let mut rows = font.buffer.clone();
    let (mut line_len, mut count) = (buffer_len, 0);
    // Each letter used so far, painted, with its width.
    let mut letters: HashMap<char, (Vec<String>, usize)> = HashMap::new();
    for c in opts.text.chars() {
        if c == '|' {
            add_line(&mut rows);
            (line_len, count) = (buffer_len, 0);
            continue;
        }
        // Characters the font lacks are skipped.
        let Some(glyph) = font.chars.get(&c.to_string().to_uppercase()) else {
            continue;
        };
        let (letter, len) = letters.entry(c).or_insert_with(|| {
            let len = get_letter_length(glyph, font.colors, opts);
            (paint_letter(glyph, font.colors, opts), len)
        });
        if line_len + space_len + *len > width || (opts.max_length > 0 && count >= opts.max_length)
        {
            add_line(&mut rows);
            (line_len, count) = (buffer_len, 0);
        }
        let top = rows.len() - font.lines;
        for (row, (space, letter)) in rows[top..].iter_mut().zip(space.iter().zip(letter)) {
            row.push_str(space);
            row.push_str(letter);
        }
        line_len += space_len + *len;
        count += 1;
    }
    rows
}

/// The blank columns before each letter, unpainted, and how many there are.
fn letter_space(font: &Font, opts: &Options) -> (Vec<String>, usize) {
    // Fonts without a letter space of their own get one column less.
    let spacing = if font.letterspace_size == 0 {
        opts.letter_spacing.saturating_sub(1)
    } else {
        opts.letter_spacing
    };
    let space = get_letter_space(&font.letterspace, spacing, opts);
    let len = get_letter_length(&space, font.colors, opts);
    (space, len)
}

/// The banner's rows, without colours. `Colors::System` adds no markup, so a
/// row holds only the columns it draws.
fn plain_rows(opts: &Options) -> Vec<String> {
    let opts = Options {
        gradient: Vec::new(),
        colors: vec![Colors::System],
        ..opts.clone()
    };
    letter_rows(&opts, wrap_width(&opts.env))
}

/// The first column a gradient over `rows` paints and the number of columns
/// it spans, measured as cfonts' `gradient::add_gradient_colors` does.
fn gradient_span(rows: &[String], opts: &Options) -> (usize, usize) {
    let first = get_first_char_position(rows, opts);
    let longest = get_longest_line_len(rows, rows.len(), opts);
    (first, longest.saturating_sub(first))
}

/// The banner's rows painted with a transition gradient as cfonts' `render`
/// paints them. cfonts 1.3.0 itself slices every letter row at the gradient's
/// first column, so an empty row (a blank line of text) panics there unless
/// that column is 0. Here an empty row stays empty.
fn gradient_rows(opts: &Options) -> Vec<String> {
    let rows = plain_rows(opts);
    let (first, width) = gradient_span(&rows, opts);
    let columns: Vec<(String, String)> =
        get_multiple_transition_colors(&opts.gradient, width, opts)
            .iter()
            .map(|hex| get_foreground_color(&Colors::Rgb(hex2rgb(hex, opts))))
            .collect();
    rows.iter()
        .map(|row| {
            // Every column up to `first` is blank.
            let mut painted: String = row.chars().take(first).collect();
            for (c, (open, close)) in row.chars().skip(first).zip(&columns) {
                painted.push_str(open);
                painted.push(c);
                painted.push_str(close);
            }
            painted
        })
        .collect()
}

/// Width, in columns, that wrapped gradient lines are fitted to. cfonts
/// 1.3.0's i8 step sums do not overflow up to here, so it paints them
/// correctly in any build. From 128 columns a debug build panics on the
/// overflow, while a release build wraps and paints correctly until
/// `gradient_overflows`.
const GRADIENT_MAX_WIDTH: usize = 127;

/// Whether cfonts 1.3.0 paints a transition gradient across `width` columns
/// and `stops` stops wrongly. `gradient::get_transition_steps` splits the
/// columns into gaps between stops, counted in i8. A gap of 127 paints a
/// flat run of the first colour, and a longer gap panics (a trap in wasm).
fn gradient_overflows(width: usize, stops: usize) -> bool {
    if stops < 2 || width <= stops {
        return false;
    }
    let gaps = stops - 1;
    let base = (width - stops) / gaps;
    let rest = width - stops - base * gaps;
    base + usize::from(rest > 0) >= 127
}

/// `Env::Browser` does not wrap lines, so a one-slot gradient banner can be
/// wider than cfonts' gradient code handles (see `gradient_overflows`). For
/// those banners only, cap the letters per line so each line fits in
/// `GRADIENT_MAX_WIDTH`. Every banner cfonts paints correctly keeps its
/// layout.
fn fit_gradient_width(opts: &mut Options) {
    let font = cfonts::font::get(&cfonts::font::load_all_fonts(), opts);
    let (_, space) = letter_space(&font, opts);
    let buffer = get_letter_length(&font.buffer, font.lines, opts);

    // Lay the letters out the way cfonts' render() breaks lines (on `|` and
    // at `max_length` letters). The longest line is an upper bound on the
    // gradient width, as it ignores the shared leading blank columns.
    let max_letters = usize::from(opts.max_length);
    let (mut widest, mut longest, mut line, mut count) = (0, buffer, buffer, 0);
    for c in opts.text.chars() {
        if c == '|' {
            (line, count) = (buffer, 0);
            continue;
        }
        let Some(letter) = font.chars.get(&c.to_string().to_uppercase()) else {
            continue;
        };
        if max_letters > 0 && count >= max_letters {
            (line, count) = (buffer, 0);
        }
        let len = get_letter_length(letter, font.colors, opts);
        widest = widest.max(len);
        line += space + len;
        count += 1;
        longest = longest.max(line);
    }
    let stops = opts.gradient.len();
    if !gradient_overflows(longest, stops) {
        return;
    }
    // The bound is too wide: measure the rows the gradient would paint.
    let (_, width) = gradient_span(&plain_rows(opts), opts);
    if !gradient_overflows(width, stops) {
        return;
    }

    let per_line = (GRADIENT_MAX_WIDTH.saturating_sub(buffer) / (space + widest).max(1)).max(1);
    let per_line = u16::try_from(per_line).unwrap_or(u16::MAX);
    opts.max_length = match opts.max_length {
        0 => per_line,
        n => n.min(per_line),
    };
}

/// Convert letters painted for `Env::Browser` into the SGR-bearing text our
/// cell pipeline expects, by rewriting `<span style="color:#rrggbb">…</span>`
/// as truecolor SGR escapes. Glyph characters are not escaped, so only those
/// exact tags are markup.
fn spans_to_sgr(body: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        let span = rest
            .strip_prefix("<span style=\"color:#")
            .and_then(|r| Some((r.get(..6)?, r.get(6..)?.strip_prefix("\">")?)))
            .filter(|(hex, _)| hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|(hex, after)| Some((u32::from_str_radix(hex, 16).ok()?, after)));
        if let Some((rgb, after)) = span {
            let [_, r, g, b] = rgb.to_be_bytes();
            let _ = write!(out, "\x1b[38;2;{r};{g};{b}m");
            rest = after;
        } else if let Some(after) = rest.strip_prefix("</span>") {
            out.push_str("\x1b[39m");
            rest = after;
        } else {
            // cfonts does not escape glyph characters, and `simple` and
            // `simple3d` draw some letters with '<'. Anything that is not
            // one of the tags above is a glyph.
            out.push('<');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Prepend and append `n` blank rows to the cfonts output. `n` newline chars
/// before the first glyph row (each is a row-break into a new empty row),
/// and `n` after the last glyph row.
fn pad_vertically(s: &str, n: u16) -> String {
    if n == 0 {
        return s.to_string();
    }
    let pad: String = "\n".repeat(n as usize);
    let mut out = String::with_capacity(s.len() + pad.len() * 2);
    out.push_str(&pad);
    out.push_str(s);
    out.push_str(&pad);
    out
}

/// Parse cfonts output into cells for the streaming pipeline.
pub fn render_cells(cfg: &RenderConfig) -> Result<Vec<Cell>, RenderError> {
    Ok(sgr::parse(&render_raw(cfg)?))
}

/// The escapes that open and close a banner's background, which
/// `sgr::parse` does not keep. Empty without a background.
#[derive(Default)]
pub struct Background {
    open: String,
    close: String,
    /// Blank rows above the background: the banner's top padding.
    lead: usize,
}

impl Background {
    pub fn new(cfg: &RenderConfig) -> Self {
        match bg_color_enum(&cfg.background) {
            Some(color) if color != BgColors::Transparent && !cfg.browser => {
                let (open, close) = get_background_color(&color);
                let lead = usize::from(cfg.padding);
                Self { open, close, lead }
            }
            _ => Self::default(),
        }
    }

    /// Bytes the background adds to a frame.
    pub fn size(&self) -> usize {
        self.open.len() + self.close.len()
    }
}

/// Apply a filter to a cell grid at frame N and append the ANSI bytes to
/// `out`, on background `bg`. Reserve `sgr::emit_capacity(cells)` plus
/// `bg.size()` up front to avoid regrowth.
pub fn emit_shaded_into<F: Filter>(
    cells: &[Cell],
    filter: &F,
    frame: u64,
    bg: &Background,
    out: &mut String,
) {
    let start = out.len();
    sgr::emit_with(cells, |c| filter.shade(c, frame), out);
    // The frame starts with a line break for each blank row. A banner with
    // no glyphs has an empty frame.
    out.insert_str(out.len().min(start + bg.lead), &bg.open);
    out.push_str(&bg.close);
}

/// Apply a filter to a cell grid at frame N and emit the ANSI bytes, without
/// a background.
pub fn emit_shaded<F: Filter>(cells: &[Cell], filter: &F, frame: u64) -> String {
    let mut out = String::with_capacity(sgr::emit_capacity(cells));
    emit_shaded_into(cells, filter, frame, &Background::default(), &mut out);
    out
}

/// Render `cfg` as one static ANSI frame. Shader modes render frame 0 of
/// their animation, as the stream and the playground do, so no glyph keeps
/// a slot sentinel colour from `render_raw`.
pub fn render_config(cfg: &RenderConfig) -> Result<String, RenderError> {
    match cfg.mode {
        Some(mode @ (Mode::Rainbow | Mode::Fire)) => {
            let raw = render_raw(cfg)?;
            let cells = sgr::parse(&raw);
            let shader = Shader::for_mode(mode, sgr::row_count(&cells));
            let bg = Background::new(cfg);
            let mut out = String::with_capacity(raw.len());
            emit_shaded_into(&cells, &shader, 0, &bg, &mut out);
            // The cells end at the last glyph. Put back the blank rows after
            // it, or after the background if there is one. Text of blank
            // lines alone gives an empty frame, and has no such rows.
            let body = raw.trim_end_matches('\n');
            if !body.is_empty() {
                out.push_str(&raw[body.len()..]);
            }
            Ok(out)
        }
        None | Some(Mode::Solid) => render_raw(cfg),
    }
}

pub fn banner() -> String {
    let cfg = RenderConfig {
        text: "SHOUT".into(),
        ..Default::default()
    };
    render_config(&cfg).unwrap_or_else(|_| String::from("SHOUT\n"))
}

#[cfg(test)]
mod tests {
    use cfonts::render;

    use super::*;

    const BG_DEFAULT: &str = "\x1b[49m";

    fn base(text: &str) -> RenderConfig {
        RenderConfig {
            text: text.into(),
            ..Default::default()
        }
    }

    #[test]
    fn empty_text_rejected() {
        assert_eq!(render_config(&base("")), Err(RenderError::EmptyText));
    }

    #[test]
    fn unknown_font_rejected() {
        let cfg = RenderConfig {
            font: "standard".into(),
            ..base("hi")
        };
        assert_eq!(render_config(&cfg), Err(RenderError::UnknownFont));
    }

    #[test]
    fn default_renders_non_empty() {
        assert!(!render_config(&base("hi")).unwrap().is_empty());
    }

    #[test]
    fn solid_red_emits_red_sgr() {
        let cfg = RenderConfig {
            color: "red".into(),
            ..base("hi")
        };
        assert!(render_config(&cfg).unwrap().contains("\x1b[31m"));
    }

    #[test]
    fn solid_mode_defaults_to_white() {
        let cfg = RenderConfig {
            mode: Some(Mode::Solid),
            ..base("hi")
        };
        assert!(render_config(&cfg).unwrap().contains("\x1b["));
    }

    #[test]
    fn fire_mode_emits_truecolor_sgr() {
        let cfg = RenderConfig {
            mode: Some(Mode::Fire),
            ..base("hi")
        };
        assert!(render_config(&cfg).unwrap().contains("\x1b[38;2;"));
    }

    #[test]
    fn rainbow_mode_emits_truecolor_sgr() {
        // Phase-2: rainbow uses the HSL shader pipeline, which always emits truecolor.
        let cfg = RenderConfig {
            mode: Some(Mode::Rainbow),
            ..base("hi")
        };
        assert!(render_config(&cfg).unwrap().contains("\x1b[38;2;"));
    }

    #[test]
    fn unknown_color_rejected() {
        let cfg = RenderConfig {
            color: "puce".into(),
            ..base("hi")
        };
        assert_eq!(render_config(&cfg), Err(RenderError::UnknownColor));
    }

    #[test]
    fn is_color_matches_supported() {
        assert!(is_color("red"));
        assert!(is_color("cyanbright"));
        assert!(!is_color("puce"));
    }

    #[test]
    fn preset_emits_truecolor() {
        let cfg = RenderConfig {
            preset: "sunset".into(),
            ..base("hi")
        };
        assert!(render_config(&cfg).unwrap().contains("\x1b[38;2;"));
    }

    #[test]
    fn preset_on_single_color_font_ok() {
        // tiny is a 1-color font; preset is 2-stop. Should render without panic.
        let cfg = RenderConfig {
            font: "tiny".into(),
            preset: "neon".into(),
            ..base("hi")
        };
        assert!(render_config(&cfg).unwrap().contains("\x1b[38;2;"));
    }

    #[test]
    fn unknown_preset_rejected() {
        let cfg = RenderConfig {
            preset: "puce".into(),
            ..base("hi")
        };
        assert_eq!(render_config(&cfg), Err(RenderError::UnknownPreset));
    }

    #[test]
    fn preset_wins_over_bare_color() {
        // Both set via path classifier; preset should drive the render.
        let cfg = RenderConfig {
            preset: "ocean".into(),
            color: "red".into(),
            ..base("hi")
        };
        // If bare color won we'd see `\x1b[31m`, not truecolor.
        let out = render_config(&cfg).unwrap();
        assert!(
            out.contains("\x1b[38;2;"),
            "expected truecolor (preset), got: {out}"
        );
        assert!(!out.contains("\x1b[31m"));
    }

    #[test]
    fn preset_on_multi_slot_font_uses_two_distinct_colors() {
        // 3d is a 2-slot font; neon has two very different stops. We expect
        // both stops to appear as solid SGR runs (cfonts `-c A,B` behavior),
        // not blended into intermediate gradient shades.
        let cfg = RenderConfig {
            font: "3d".into(),
            preset: "neon".into(),
            ..base("hi")
        };
        let out = render_config(&cfg).unwrap();
        // neon stops: #ff00ea and #00eaff
        assert!(
            out.contains("\x1b[38;2;255;0;234m"),
            "expected slot-1 color in output"
        );
        assert!(
            out.contains("\x1b[38;2;0;234;255m"),
            "expected slot-2 color in output"
        );
    }

    #[test]
    fn rainbow_on_multi_slot_font_tags_slots() {
        // Cells from a 2-slot font under rainbow should arrive tagged with
        // both slot sentinels so the shader can differentiate them.
        let cfg = RenderConfig {
            font: "3d".into(),
            mode: Some(Mode::Rainbow),
            ..base("hi")
        };
        let cells = render_cells(&cfg).unwrap();
        let has_s0 = cells.iter().any(|c| c.rgb == Some(SLOT_SENTINELS[0]));
        let has_s1 = cells.iter().any(|c| c.rgb == Some(SLOT_SENTINELS[1]));
        assert!(has_s0 && has_s1, "expected both slot sentinels in cells");
    }

    #[test]
    fn fire_on_multi_slot_font_tags_slots() {
        let cfg = RenderConfig {
            font: "3d".into(),
            mode: Some(Mode::Fire),
            ..base("hi")
        };
        let cells = render_cells(&cfg).unwrap();
        let has_s0 = cells.iter().any(|c| c.rgb == Some(SLOT_SENTINELS[0]));
        let has_s1 = cells.iter().any(|c| c.rgb == Some(SLOT_SENTINELS[1]));
        assert!(has_s0 && has_s1, "expected both slot sentinels in cells");
    }

    /// `s` without its SGR escapes: the glyphs and line breaks.
    fn strip_sgr(s: &str) -> String {
        let mut out = String::new();
        let mut rest = s;
        while let Some(i) = rest.find('\x1b') {
            out.push_str(&rest[..i]);
            rest = rest[i..].split_once('m').map_or("", |(_, r)| r);
        }
        out.push_str(rest);
        out
    }

    #[test]
    fn static_fire_paints_glyphs_in_fire_colours() {
        // No glyph keeps a slot sentinel colour, on multi-slot or one-slot
        // fonts, and every glyph is a flame or ember colour. Spaces keep
        // the colour cfonts gave them, as in the animation; they draw
        // nothing.
        for font in ["3d", "block", "chrome", "tiny"] {
            let cfg = RenderConfig {
                font: font.into(),
                mode: Some(Mode::Fire),
                ..base("hi")
            };
            let out = render_config(&cfg).unwrap();
            let glyphs: Vec<Cell> = sgr::parse(&out)
                .into_iter()
                .filter(|c| c.ch != ' ')
                .collect();
            assert!(!glyphs.is_empty(), "{font}");
            for c in glyphs {
                assert_eq!(crate::shader::slot_of(&c), None, "{font}: {c:?}");
                let (r, g, b) = c.rgb.unwrap_or_else(|| panic!("{font}: bare {c:?}"));
                assert!(r > g && b <= 40, "{font}: {c:?} is not a fire colour");
            }
        }
    }

    #[test]
    fn static_shaded_keeps_the_solid_layout() {
        // The shaded modes recolour the glyphs of the solid render and keep
        // everything around them: the padding rows above and below, the
        // final newline and the background.
        for font in ["block", "chrome", "tiny"] {
            for padding in [0, 1, 2] {
                for bg in ["", "red"] {
                    let cfg = |mode| RenderConfig {
                        font: font.into(),
                        mode: Some(mode),
                        padding,
                        background: bg.into(),
                        ..base("hi")
                    };
                    let solid = render_config(&cfg(Mode::Solid)).unwrap();
                    for mode in [Mode::Fire, Mode::Rainbow] {
                        let out = render_config(&cfg(mode)).unwrap();
                        let at = format!("{font} pad {padding} bg {bg:?} {mode:?}");
                        assert_eq!(strip_sgr(&out), strip_sgr(&solid), "{at}");
                        let opens = |s: &str| s.matches("\x1b[41m").count();
                        assert_eq!(opens(&out), opens(&solid), "{at}");
                        // The background opens after the padding rows, as
                        // in the solid render, so they stay unpainted.
                        let before_bg = |s: &str| s.find("\x1b[41m").map(|i| s[..i].to_string());
                        assert_eq!(before_bg(&out), before_bg(&solid), "{at}");
                        let tail = |s: &str| {
                            let body = s.trim_end_matches('\n');
                            (s.len() - body.len(), body.ends_with(BG_DEFAULT))
                        };
                        assert_eq!(tail(&out), tail(&solid), "{at}");
                    }
                }
            }
        }
    }

    #[test]
    fn spans_to_sgr_rewrites_spans() {
        let in_ = "<span style=\"color:#ff00aa\">A█</span>\n<span style=\"color:#00aaff\">B</span>";
        assert_eq!(
            spans_to_sgr(in_),
            "\x1b[38;2;255;0;170mA█\x1b[39m\n\x1b[38;2;0;170;255mB\x1b[39m"
        );
    }

    #[test]
    fn spans_to_sgr_keeps_glyph_angle_brackets() {
        // cfonts does not escape glyphs, so a '<' in a letter reaches us raw.
        let in_ = "<span style=\"color:#ff0000\">| <</span> >\x1b[39m\n<>";
        assert_eq!(
            spans_to_sgr(in_),
            "\x1b[38;2;255;0;0m| <\x1b[39m >\x1b[39m\n<>"
        );
    }

    #[test]
    fn browser_render_keeps_glyph_angle_brackets() {
        // `simple` and `simple3d` draw these letters with '<'. Env::Cli
        // output carries no HTML, so it shows where every glyph belongs.
        // Env::Cli wraps at 80 columns, so render one letter at a time to
        // keep it on one line.
        let letters = [("simple", "$kx"), ("simple3d", "&38kx")]
            .into_iter()
            .flat_map(|(font, text)| text.chars().map(move |c| (font, c)));
        for (font, letter) in letters {
            for (mode, preset) in [
                (Some(Mode::Fire), ""),
                (Some(Mode::Rainbow), ""),
                (Some(Mode::Solid), "sunset"),
                (None, ""),
            ] {
                let cfg = RenderConfig {
                    text: letter.into(),
                    font: font.into(),
                    mode,
                    preset: preset.into(),
                    padding: 0,
                    ..Default::default()
                };
                let cli = render_cells(&cfg).unwrap();
                let browser = render_cells(&RenderConfig {
                    browser: true,
                    ..cfg.clone()
                })
                .unwrap();
                assert!(cli.iter().any(|c| c.ch == '<'), "{font} {letter}: no '<'");
                assert_eq!(
                    layout(&browser),
                    layout(&cli),
                    "{font} {letter} {mode:?} {preset}"
                );
            }
        }
    }

    #[test]
    fn static_shaded_text_without_glyphs_is_empty() {
        for mode in [Mode::Fire, Mode::Rainbow] {
            let cfg = RenderConfig {
                mode: Some(mode),
                ..base("||")
            };
            assert_eq!(render_config(&cfg).unwrap(), "", "{mode:?}");
        }
    }

    #[test]
    fn browser_render_has_no_background() {
        // The playground tints its page instead.
        for mode in [Mode::Fire, Mode::Rainbow, Mode::Solid] {
            let cfg = |bg: &str| RenderConfig {
                background: bg.into(),
                ..browser_cfg("hi", "tiny", mode, "")
            };
            assert_eq!(render_config(&cfg("red")), render_config(&cfg("")));
        }
    }

    #[test]
    fn browser_no_wrap_at_80_cols() {
        // Long input that would wrap at terminal_width=80 in Env::Cli. In
        // browser mode the wrap ceiling is 0xFFFF, so output stays one line.
        let cfg = RenderConfig {
            text: "ABCDEFGHIJ".into(),
            font: "block".into(),
            browser: true,
            padding: 0,
            ..Default::default()
        };
        let out = render_config(&cfg).unwrap();
        // block font is 6 rows tall — one unwrapped banner should produce 5
        // newlines (between rows). A wrap would double that.
        let lines = out.matches('\n').count();
        assert!(
            lines <= 6,
            "expected <=6 line breaks (one banner), got {lines} in {out:?}"
        );
        assert!(!out.contains("<span"), "span leaked: {out:?}");
    }

    #[test]
    fn gradient_overflows_at_a_gap_of_127() {
        // Two stops: one gap of width - 2 columns. Checked against a release
        // build of cfonts 1.3.0: 128 paints correctly, 129 paints a flat run
        // and 130 panics.
        assert!(!gradient_overflows(128, 2));
        assert!(gradient_overflows(129, 2));
        assert!(gradient_overflows(130, 2));
        // Three stops (Fire): two gaps, the spare column goes to the last.
        assert!(!gradient_overflows(255, 3));
        assert!(gradient_overflows(256, 3));
        assert!(!gradient_overflows(1, 2));
    }

    fn browser_cfg(text: &str, font: &str, mode: Mode, preset: &str) -> RenderConfig {
        RenderConfig {
            text: text.into(),
            font: font.into(),
            mode: Some(mode),
            preset: preset.into(),
            browser: true,
            padding: 0,
            ..Default::default()
        }
    }

    fn layout(cells: &[Cell]) -> Vec<(u16, u16, char)> {
        cells.iter().map(|c| (c.row, c.col, c.ch)).collect()
    }

    #[test]
    fn browser_gradient_too_wide_wraps() {
        // One line of this pangram in a one-slot font is over 300 columns.
        // cfonts' transition gradient panicked on it, a trap in the wasm
        // playground. A debug build panics from 128 columns, so rendering
        // here at all shows each line fits.
        let text = "the quick brown fox jumps over the lazy dog";
        for cfg in [
            browser_cfg(text, "simple", Mode::Fire, ""),
            browser_cfg(text, "tiny", Mode::Solid, "sunset"),
        ] {
            let cells = render_cells(&cfg).unwrap();
            let cols = cells.iter().map(|c| c.col + 1).max().unwrap();
            assert!(
                usize::from(cols) <= GRADIENT_MAX_WIDTH,
                "{}: {cols} columns",
                cfg.font
            );
            // Wrapped onto more than one banner line.
            let one_line = render_cells(&browser_cfg("t", &cfg.font, Mode::Rainbow, "")).unwrap();
            assert!(sgr::row_count(&cells) > sgr::row_count(&one_line));
        }
    }

    #[test]
    fn browser_gradient_that_fits_keeps_layout() {
        // Too many letters for one line of 127 columns, but the line breaks
        // keep each line narrow, so cfonts paints it correctly as it is.
        // Rainbow on a one-slot font skips the gradient, so it shows the
        // layout without any fitting.
        let text = "the quick|brown fox|jumps over|the lazy dog";
        let fire = render_cells(&browser_cfg(text, "simple", Mode::Fire, "")).unwrap();
        let rainbow = render_cells(&browser_cfg(text, "simple", Mode::Rainbow, "")).unwrap();
        assert_eq!(layout(&fire), layout(&rainbow));
    }

    /// The banner above, inside and below a red background (all of it in
    /// the first part without one), without SGR escapes.
    fn bg_parts(s: &str) -> Vec<String> {
        s.split("\x1b[41m")
            .flat_map(|part| part.split(BG_DEFAULT))
            .map(strip_sgr)
            .collect()
    }

    #[test]
    fn gradient_with_a_blank_line_keeps_the_solid_layout() {
        // cfonts panics on an empty row when every letter row starts with a
        // blank column, as most of these do on a one-slot gradient.
        let texts = [
            "A|", "A||B", "A|||B||", "|A", "||A|", "  A||  B", "   |", " | ", "A|\u{e9}",
            "\u{e9}|A",
        ];
        for font in ["tiny", "simple", "simpleblock", "simple3d", "console"] {
            for (mode, preset, bg) in [
                // No fire with a background: `render_config` drops trailing
                // blank rows there, as it does for rainbow.
                (Mode::Fire, "", ""),
                (Mode::Solid, "sunset", ""),
                (Mode::Solid, "sunset", "red"),
            ] {
                for (text, letter_spacing, max_length, browser) in texts
                    .iter()
                    .flat_map(|t| [0, 1, 2, 10].map(|ls| (t, ls)))
                    .flat_map(|(t, ls)| [0, 1].map(|ml| (t, ls, ml)))
                    .flat_map(|(t, ls, ml)| [false, true].map(|b| (*t, ls, ml, b)))
                {
                    let cfg = RenderConfig {
                        font: font.into(),
                        mode: Some(mode),
                        preset: preset.into(),
                        background: bg.into(),
                        letter_spacing,
                        max_length,
                        browser,
                        ..base(text)
                    };
                    let solid = RenderConfig {
                        mode: Some(Mode::Solid),
                        preset: String::new(),
                        ..cfg.clone()
                    };
                    assert_eq!(
                        bg_parts(&render_config(&cfg).unwrap()),
                        bg_parts(&render_config(&solid).unwrap()),
                        "{cfg:?}"
                    );
                }
            }
        }
    }

    /// The width cfonts wraps `Env::Cli` at here. It asks the terminal the
    /// tests run in, if there is one.
    fn cfonts_width() -> usize {
        let rows = render(Options {
            text: "i".repeat(1000),
            font: cfonts::Fonts::FontConsole,
            letter_spacing: 0,
            spaceless: true,
            ..Options::default()
        });
        rows.vec[0].len()
    }

    #[test]
    fn letter_rows_match_cfonts() {
        let cli_width = cfonts_width();
        let slots = SLOT_SENTINELS.map(|(r, g, b)| Colors::Rgb(Rgb::Val(r, g, b)));
        let colors = [vec![Colors::System], vec![Colors::Red], slots.to_vec()];
        let texts = [
            "Hi",
            "|A||b|",
            // Unknown characters, and uppercase forms of several letters or
            // of another script.
            "\u{e9}A\u{65e5}|\u{df} \u{149}\u{fb01}\u{17f}\u{131}",
            "the quick brown fox jumps",
        ];
        for font in fonts::FONTS {
            for (env, width) in [(Env::Cli, cli_width), (Env::Browser, 0xFFFF)] {
                for (letter_spacing, max_length) in
                    [(0, 0), (1, 0), (2, 3), (10, 1), (3, 200), (0, 2)]
                {
                    for (colors, text) in colors.iter().flat_map(|c| texts.map(|t| (c, t))) {
                        let opts = Options {
                            text: text.into(),
                            font: resolve(font).unwrap(),
                            letter_spacing,
                            max_length,
                            spaceless: true,
                            colors: colors.clone(),
                            env: env.clone(),
                            ..Options::default()
                        };
                        assert_eq!(
                            letter_rows(&opts, width),
                            render(opts.clone()).vec,
                            "{opts:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn letter_rows_wrap_where_cfonts_does() {
        // `console` letters are one column wide, so some of these lines end
        // exactly at the limit. `3d` starts each line with a buffer. The
        // letter before the `|` must not count towards the next line.
        let width = cfonts_width();
        for (font, columns) in [("console", 1), ("tiny", 4), ("3d", 12)] {
            for letter_spacing in 0..6 {
                let opts = Options {
                    text: format!("a|{}", "a".repeat(2 * width / columns)),
                    font: resolve(font).unwrap(),
                    letter_spacing,
                    spaceless: true,
                    ..Options::default()
                };
                let rows = letter_rows(&opts, width);
                assert_eq!(rows, render(opts).vec, "{font} {letter_spacing}");
            }
        }
    }

    #[test]
    fn cli_wraps_at_80_columns() {
        // Whatever the terminal, as the Worker has none.
        let cfg = RenderConfig {
            font: "console".into(),
            padding: 0,
            ..base(&"a".repeat(81))
        };
        assert_eq!(
            render_config(&cfg).unwrap(),
            format!("{}\n\na", "a".repeat(80))
        );
    }

    #[test]
    fn background_matches_cfonts() {
        for text in ["hi", "|h||i|"] {
            let cfg = RenderConfig {
                color: "blue".into(),
                background: "red".into(),
                padding: 0,
                ..base(text)
            };
            let opts = Options {
                text: text.into(),
                colors: vec![Colors::Blue],
                background: BgColors::Red,
                spaceless: true,
                ..Options::default()
            };
            assert_eq!(render_config(&cfg).unwrap(), render(opts).text, "{text}");
        }
    }

    #[test]
    fn gradient_without_blank_lines_matches_cfonts() {
        // Pins the gradient's first column and width to cfonts' own.
        for font in ["tiny", "simple", "simpleblock", "simple3d", "console"] {
            for text in ["Hi", "A|Bib", "  A|   B"] {
                let opts = Options {
                    text: text.into(),
                    font: resolve(font).unwrap(),
                    gradient: vec!["#ff0000".into(), "#ff9900".into(), "#ffff00".into()],
                    transition_gradient: true,
                    spaceless: true,
                    // No wrapping at the width of the tests' terminal.
                    env: Env::Browser,
                    ..Options::default()
                };
                assert_eq!(
                    gradient_rows(&opts),
                    render(opts.clone()).vec,
                    "{font} {text}"
                );
            }
        }
    }

    #[test]
    fn blank_line_leaves_the_gradient_on_the_letters() {
        // The blank line must not move the gradient's first column: the
        // letters keep the colours they have without it.
        for text in ["A|B", "  A|  B"] {
            for (mode, preset) in [(Mode::Fire, ""), (Mode::Solid, "sunset")] {
                let painted_rows = |text: &str| -> Vec<String> {
                    let cfg = RenderConfig {
                        font: "tiny".into(),
                        mode: Some(mode),
                        preset: preset.into(),
                        ..base(text)
                    };
                    let raw = render_raw(&cfg).unwrap();
                    let rows = raw.lines().filter(|r| !r.is_empty());
                    rows.map(String::from).collect()
                };
                assert_eq!(
                    painted_rows(&text.replace('|', "||")),
                    painted_rows(text),
                    "{text} {mode:?}"
                );
            }
        }
    }

    #[test]
    fn render_cells_returns_non_empty() {
        let cfg = RenderConfig {
            mode: Some(Mode::Fire),
            ..base("hi")
        };
        let cells = render_cells(&cfg).unwrap();
        assert!(!cells.is_empty());
        assert!(cells.iter().any(|c| c.rgb.is_some()));
    }

    fn check_capacity<F: Filter>(cells: &[Cell], filter: &F) {
        for frame in 0..8 {
            let out = emit_shaded(cells, filter, frame);
            assert!(out.len() <= sgr::emit_capacity(cells), "frame {frame}");
        }
    }

    #[test]
    fn emit_shaded_fits_capacity() {
        use crate::shader::{Identity, Rainbow};
        for mode in [Mode::Solid, Mode::Rainbow, Mode::Fire] {
            let cells = render_cells(&RenderConfig {
                mode: Some(mode),
                ..base("shout.sh")
            })
            .unwrap();
            let rows = sgr::row_count(&cells);
            check_capacity(&cells, &Shader::for_mode(mode, rows));
        }
        // Worst case: every cell opens a new three-digit colour and is a
        // 4-byte char.
        let worst: Vec<Cell> = (0..40u16)
            .map(|i| Cell {
                ch: '\u{1D11E}',
                rgb: Some((255 - (i % 2) as u8, 200, 100)),
                row: i / 10,
                col: i % 10,
            })
            .collect();
        check_capacity(&worst, &Identity);
        check_capacity(&[], &Rainbow);
    }

    #[test]
    fn color_enum_maps_every_name() {
        let table = [
            ("red", Colors::Red),
            ("green", Colors::Green),
            ("blue", Colors::Blue),
            ("yellow", Colors::Yellow),
            ("cyan", Colors::Cyan),
            ("magenta", Colors::Magenta),
            ("white", Colors::White),
            ("gray", Colors::Gray),
            ("redbright", Colors::RedBright),
            ("greenbright", Colors::GreenBright),
            ("bluebright", Colors::BlueBright),
            ("yellowbright", Colors::YellowBright),
            ("cyanbright", Colors::CyanBright),
            ("magentabright", Colors::MagentaBright),
            ("whitebright", Colors::WhiteBright),
        ];
        for (name, want) in table {
            assert_eq!(color_enum(name), Some(want), "{name}");
            assert!(is_color(name), "{name}");
        }
    }

    #[test]
    fn color_enum_rejects_other_names() {
        // `graybright` is not a colour: gray has no `*bright` variant.
        // Background-only names, the empty name and other casings are not
        // colours either.
        for name in [
            "graybright",
            "black",
            "transparent",
            "",
            "Red",
            "RED",
            " red",
            "red ",
            "puce",
        ] {
            assert_eq!(color_enum(name), None, "{name:?}");
            assert!(!is_color(name), "{name:?}");
        }
    }

    #[test]
    fn bg_color_enum_maps_every_name() {
        let table = [
            ("", BgColors::Transparent),
            ("transparent", BgColors::Transparent),
            ("black", BgColors::Black),
            ("red", BgColors::Red),
            ("green", BgColors::Green),
            ("blue", BgColors::Blue),
            ("yellow", BgColors::Yellow),
            ("cyan", BgColors::Cyan),
            ("magenta", BgColors::Magenta),
            ("white", BgColors::White),
            ("gray", BgColors::Gray),
            ("redbright", BgColors::RedBright),
            ("greenbright", BgColors::GreenBright),
            ("bluebright", BgColors::BlueBright),
            ("yellowbright", BgColors::YellowBright),
            ("cyanbright", BgColors::CyanBright),
            ("magentabright", BgColors::MagentaBright),
            ("whitebright", BgColors::WhiteBright),
        ];
        for (name, want) in table {
            assert_eq!(bg_color_enum(name), Some(want), "{name:?}");
            assert!(is_bg_color(name), "{name:?}");
        }
    }

    #[test]
    fn bg_color_enum_rejects_other_names() {
        for name in ["graybright", "Black", "RED", " red", "puce", "none"] {
            assert_eq!(bg_color_enum(name), None, "{name:?}");
            assert!(!is_bg_color(name), "{name:?}");
        }
    }

    #[test]
    fn graybright_is_an_unknown_color() {
        for mode in [None, Some(Mode::Solid)] {
            let cfg = RenderConfig {
                mode,
                color: "graybright".into(),
                ..base("hi")
            };
            assert_eq!(check(&cfg), Err(RenderError::UnknownColor), "{mode:?}");
            assert_eq!(render_config(&cfg), Err(RenderError::UnknownColor));
        }
    }

    #[test]
    fn background_reaches_the_render() {
        let with_bg = |bg: &str| {
            render_config(&RenderConfig {
                background: bg.into(),
                ..base("hi")
            })
            .unwrap()
        };
        let plain = with_bg("");
        assert!(!plain.contains("\x1b[41m"));
        assert!(with_bg("red").contains("\x1b[41m"));
        assert_eq!(with_bg("transparent"), plain);
        // An unknown background renders as transparent, not as an error.
        assert_eq!(with_bg("puce"), plain);
    }

    #[test]
    fn solid_mode_uses_the_named_color() {
        let solid = RenderConfig {
            mode: Some(Mode::Solid),
            color: "red".into(),
            ..base("hi")
        };
        let out = render_config(&solid).unwrap();
        assert!(out.contains("\x1b[31m"));
        let bare = RenderConfig {
            mode: None,
            ..solid.clone()
        };
        assert_eq!(out, render_config(&bare).unwrap());
    }

    #[test]
    fn preset_on_three_slot_font_repeats_last_stop() {
        // chrome has 3 slots and neon 2 stops: the third slot takes the
        // last stop again, so only the two stop colours appear.
        let cfg = RenderConfig {
            font: "chrome".into(),
            preset: "neon".into(),
            ..base("hi")
        };
        let stops = [Some((255, 0, 234)), Some((0, 234, 255))];
        let cells = render_cells(&cfg).unwrap();
        for c in cells.iter().filter(|c| c.ch != ' ') {
            assert!(stops.contains(&c.rgb), "{c:?}");
        }
        for stop in stops {
            assert!(cells.iter().any(|c| c.rgb == stop), "{stop:?} missing");
        }
    }

    #[test]
    fn browser_gradient_skips_letters_the_font_lacks() {
        // A letter missing from the font adds nothing to the measured width
        // and nothing to the render, also when the line is wide enough to be
        // fitted.
        for text in ["hi", "the quick brown fox jumps over the lazy dog"] {
            let with = text.replacen('i', "i\u{e9}", 1);
            let with = render_cells(&browser_cfg(&with, "simple", Mode::Fire, "")).unwrap();
            let without = render_cells(&browser_cfg(text, "simple", Mode::Fire, "")).unwrap();
            assert_eq!(layout(&with), layout(&without), "{text}");
        }
    }

    #[test]
    fn browser_gradient_breaks_at_max_length() {
        let cfg = |max_length| RenderConfig {
            max_length,
            ..browser_cfg("abc", "simple", Mode::Fire, "")
        };
        let one_line = sgr::row_count(&render_cells(&cfg(0)).unwrap());
        let wrapped = sgr::row_count(&render_cells(&cfg(1)).unwrap());
        assert!(wrapped > one_line, "{wrapped} rows vs {one_line}");
    }

    #[test]
    fn browser_gradient_measures_before_wrapping() {
        // The letter-width bound for this line overflows the gradient, but
        // the gradient cfonts paints skips the leading blank columns and
        // spans 126, so the banner keeps its single line of 130 columns.
        let cfg = |text: &str| RenderConfig {
            letter_spacing: 3,
            ..browser_cfg(text, "simpleblock", Mode::Solid, "sunset")
        };
        let cells = render_cells(&cfg(&"i".repeat(13))).unwrap();
        let one_letter = render_cells(&cfg("i")).unwrap();
        assert_eq!(sgr::row_count(&cells), sgr::row_count(&one_letter));
        let cols = cells.iter().map(|c| c.col + 1).max().unwrap();
        assert_eq!(cols, 130);
    }

    #[test]
    fn browser_gradient_caps_a_wide_max_length() {
        // A max_length wider than fits is lowered to the fitted letters per
        // line, so it renders as if no max_length were given.
        let text = "the quick brown fox jumps over the lazy dog";
        let cfg = |max_length| RenderConfig {
            max_length,
            ..browser_cfg(text, "simple", Mode::Fire, "")
        };
        let capped = render_cells(&cfg(60)).unwrap();
        let cols = capped.iter().map(|c| c.col + 1).max().unwrap();
        assert!(usize::from(cols) <= GRADIENT_MAX_WIDTH, "{cols} columns");
        assert_eq!(layout(&capped), layout(&render_cells(&cfg(0)).unwrap()));
        // A max_length narrower than the fitted line is kept.
        let narrow = sgr::row_count(&render_cells(&cfg(3)).unwrap());
        assert!(narrow > sgr::row_count(&capped), "{narrow} rows");
    }

    #[test]
    fn unknown_color_message_matches_color_table() {
        let msg = RenderError::UnknownColor.message();
        for c in [
            "red", "green", "blue", "yellow", "cyan", "magenta", "white", "gray",
        ] {
            assert!(is_color(c), "{c}");
            assert!(msg.contains(&format!("`{c}`")), "{c} missing from message");
            assert_eq!(is_color(&format!("{c}bright")), c != "gray", "{c}bright");
        }
        assert!(msg.contains("all but `gray`"), "{msg}");
    }

    #[test]
    fn bg_names_are_the_color_names_plus_black_and_none() {
        // A foreground name missing from BG_COLORS would make `bg=` with it
        // silently transparent.
        let mut fg: Vec<&str> = COLORS.iter().map(|(n, _)| *n).collect();
        fg.extend(["", "transparent", "black"]);
        fg.sort_unstable();
        let mut bg: Vec<&str> = BG_COLORS.iter().map(|(n, _)| *n).collect();
        bg.sort_unstable();
        assert_eq!(fg, bg);
    }
}
