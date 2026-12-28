// shout.sh — curl-friendly ANSI banner service
// Copyright (C) 2026 Ryan Lewis
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.

use std::num::IntErrorKind;

use percent_encoding::percent_decode_str;

use crate::fonts::is_font;
use crate::presets::is_preset;
use crate::render::is_color;

/// Percent-decode a URL segment as UTF-8, falling back to the raw input on
/// invalid sequences. We decode text payloads (not the directive structure)
/// so `%7C` → `|`, `%20` → space, etc. reach cfonts as intended.
fn decode(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}

pub const MAX_TEXT_LEN: usize = 200;
pub const DEFAULT_FONT: &str = "block";
pub const DEFAULT_FPS: u32 = 10;
pub const MAX_FPS: u32 = 30;
pub const DEFAULT_TIMEOUT: u32 = 60;
pub const MAX_TIMEOUT: u32 = 300;

/// Hard cap on path + query combined. The fallback handler rejects anything
/// larger with 414 so we never alloc / decode multi-KB user input.
pub const MAX_URL_LEN: usize = 512;
/// Cap on `{name}` path params on `/fonts/{name}` and `/presets/{name}`.
pub const MAX_PARAM_LEN: usize = 64;
/// Max `+`-separated tokens we'll classify in a directive segment.
pub const MAX_DIRECTIVE_TOKENS: usize = 16;
/// Max characters in a single directive token (pre-lowercase). Anything
/// longer can't be a real directive so we skip it without allocating.
pub const MAX_TOKEN_LEN: usize = 32;
/// Max `&`-separated pairs we'll honor in a query string.
pub const MAX_QUERY_PAIRS: usize = 32;
/// Max characters in a single query value.
pub const MAX_QUERY_VALUE_LEN: usize = 64;
/// Max `|` line-break characters in the text payload. cfonts turns each `|`
/// into an extra banner row, so without a cap a 200-char text could produce
/// hundreds of glyph rows.
pub const MAX_LINE_BREAKS: usize = 8;

pub const DEFAULT_LETTER_SPACING: u16 = 1;
pub const MAX_LETTER_SPACING: u16 = 10;
/// Blank rows above and below the banner. Replaces cfonts' hardcoded
/// 2-row padding (which is toggled on/off by `spaceless`) with a continuous
/// knob. Default 2 to match cfonts' non-spaceless behavior.
pub const DEFAULT_PADDING: u16 = 2;
pub const MAX_PADDING: u16 = 10;
/// 0 means "no limit" — cfonts treats it that way too.
pub const MAX_MAX_LENGTH: u16 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Solid,
    Rainbow,
    Fire,
}

impl Mode {
    pub fn from_token(tok: &str) -> Option<Self> {
        Some(match tok {
            "solid" => Self::Solid,
            "rainbow" => Self::Rainbow,
            "fire" => Self::Fire,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderConfig {
    pub text: String,
    pub font: String,
    pub mode: Option<Mode>,
    pub color: String,
    pub preset: String,
    pub json: bool,
    pub animate: bool,
    pub once: bool,
    pub fps: u32,
    pub timeout: u32,
    pub letter_spacing: u16,
    pub max_length: u16,
    pub padding: u16,
    pub background: String,
    /// Internal: when true, render.rs drives cfonts with `Env::Browser` so
    /// the wrap at 80 columns is lifted. Output is normalized back to the
    /// SGR format the cell pipeline expects.
    pub browser: bool,
}

impl Default for RenderConfig {
    fn default() -> Self {
        Self {
            text: String::new(),
            font: DEFAULT_FONT.to_string(),
            mode: None,
            color: String::new(),
            preset: String::new(),
            json: false,
            animate: false,
            once: false,
            fps: DEFAULT_FPS,
            timeout: DEFAULT_TIMEOUT,
            letter_spacing: DEFAULT_LETTER_SPACING,
            max_length: 0,
            padding: DEFAULT_PADDING,
            background: String::new(),
            browser: false,
        }
    }
}

impl RenderConfig {
    /// Animation is on by default for rainbow/fire; off for solid/bare color.
    /// `once` and JSON always force static. `animate` overrides the default.
    pub fn should_animate(&self) -> bool {
        if self.once || self.json {
            return false;
        }
        if self.animate {
            return true;
        }
        matches!(self.mode, Some(Mode::Rainbow) | Some(Mode::Fire))
    }
}

const LAYOUTS: &[&str] = &["full", "kern", "smush"];

pub fn parse(path: &str, query: Option<&str>) -> RenderConfig {
    let mut cfg = RenderConfig::default();
    let raw = path.strip_prefix('/').unwrap_or(path);
    // Belt-and-braces: the server layer rejects oversize URLs with 414, but
    // other callers (wasm, tests) hit `parse` directly. Truncate the raw
    // path so nothing downstream has to cope with megabytes of input.
    let raw = truncate_chars(raw, MAX_URL_LEN);
    parse_path(&raw, &mut cfg);
    if let Some(q) = query {
        let q = truncate_chars(q, MAX_URL_LEN);
        apply_query(&q, &mut cfg);
    }
    cfg.text = clean_text(&cfg.text);
    cfg
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    s.chars().take(max).collect()
}

/// Everything `parse` does to decoded banner text. The playground preview
/// calls this too, so that it shows what its curl line prints.
pub fn clean_text(s: &str) -> String {
    truncate_chars(&sanitize_text(s), MAX_TEXT_LEN)
}

/// Drop ASCII control characters (incl. ESC) and unicode bidi-override
/// formatting chars before handing text to cfonts. Without this a caller
/// could embed `%1B[...` to smuggle terminal escape sequences, or bidi
/// overrides (U+202A..202E, U+2066..2069) to visually reorder characters
/// in a way that disguises the rendered banner when shared elsewhere.
fn sanitize_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut breaks = 0usize;
    for c in s.chars() {
        if c == '|' {
            if breaks >= MAX_LINE_BREAKS {
                continue;
            }
            breaks += 1;
            out.push(c);
            continue;
        }
        if c.is_control() || is_bidi_formatting(c) {
            continue;
        }
        out.push(c);
    }
    out
}

/// Unicode directional formatting / isolate code points. These don't count
/// as control characters by `char::is_control()` but can flip the visible
/// order of subsequent text in many terminals.
fn is_bidi_formatting(c: char) -> bool {
    matches!(
        c,
        '\u{202A}'..='\u{202E}'  // LRE, RLE, PDF, LRO, RLO
        | '\u{2066}'..='\u{2069}' // LRI, RLI, FSI, PDI
        | '\u{FEFF}'             // BOM / zero-width no-break space
    )
}

fn parse_path(raw: &str, cfg: &mut RenderConfig) {
    let Some(slash) = raw.find('/') else {
        cfg.text = decode(&raw.replace('+', " "));
        return;
    };
    let first = &raw[..slash];
    let rest = &raw[slash + 1..];
    if parse_directives(first, cfg) {
        cfg.text = decode(&rest.replace('+', " "));
    } else {
        cfg.text = decode(&raw.replace('+', " "));
    }
}

/// Classification order: font, mode, preset, color, flag, layout, width.
/// Unknown tokens are ignored when any token matched; otherwise the caller
/// treats the whole path as text.
fn parse_directives(seg: &str, cfg: &mut RenderConfig) -> bool {
    let mut matched = false;
    for tok_raw in seg.split('+').take(MAX_DIRECTIVE_TOKENS) {
        // Skip oversize tokens without lowercasing — no real directive is
        // this long, so it's either junk or an attempt to blow up alloc.
        if tok_raw.len() > MAX_TOKEN_LEN {
            continue;
        }
        let tok = tok_raw.to_lowercase();
        if is_font(&tok) {
            cfg.font = tok;
            matched = true;
        } else if let Some(m) = Mode::from_token(&tok) {
            cfg.mode = Some(m);
            matched = true;
        } else if is_preset(&tok) {
            cfg.preset = tok;
            matched = true;
        } else if is_color(&tok) {
            cfg.color = tok;
            matched = true;
        } else if tok == "animate" {
            cfg.animate = true;
            matched = true;
        } else if tok == "once" {
            cfg.once = true;
            matched = true;
        } else if tok == "spaceless" {
            // Legacy alias: `spaceless` === `padding=0`.
            cfg.padding = 0;
            matched = true;
        } else if is_layout(&tok) {
            matched = true;
        } else if let Some(rest) = tok.strip_prefix('w')
            && !rest.is_empty()
            && let Ok(n) = rest.parse::<u32>()
            && n > 0
        {
            matched = true;
        }
    }
    matched
}

fn is_layout(tok: &str) -> bool {
    LAYOUTS.contains(&tok)
}

/// How a query key changes the config. `Flag` keys also work bare
/// (`?once`), which reads as `Some(true)`; `Value` keys ignore an empty
/// value. Values reach the setter lowercased.
#[derive(Clone, Copy)]
enum Setter {
    Flag(fn(&mut RenderConfig, Option<bool>)),
    Value(fn(&mut RenderConfig, String)),
}

/// Query keys (with their aliases) and what each one sets. Keys are
/// case-sensitive.
const QUERY_KEYS: &[(&[&str], Setter)] = &[
    (&["font"], Setter::Value(|cfg, v| cfg.font = v)),
    (
        &["mode"],
        Setter::Value(|cfg, v| cfg.mode = Mode::from_token(&v).or(cfg.mode)),
    ),
    (&["color"], Setter::Value(|cfg, v| cfg.color = v)),
    (&["preset"], Setter::Value(|cfg, v| cfg.preset = v)),
    (&["format"], Setter::Value(|cfg, v| cfg.json = v == "json")),
    (
        &["bg", "background"],
        Setter::Value(|cfg, v| cfg.background = v),
    ),
    (
        &["animate"],
        Setter::Flag(|cfg, b| match b {
            Some(true) => cfg.animate = true,
            // Rainbow and fire animate by default, so `false` has to
            // force a static frame rather than just clear the override.
            Some(false) => {
                cfg.animate = false;
                cfg.once = true;
            }
            None => {}
        }),
    ),
    (
        &["once"],
        Setter::Flag(|cfg, b| {
            if let Some(b) = b {
                cfg.once = b;
            }
        }),
    ),
    (
        &["spaceless"],
        // Unrecognised values keep their old meaning (spaceless on).
        Setter::Flag(|cfg, b| {
            if b != Some(false) {
                cfg.padding = 0;
            }
        }),
    ),
    (
        &["fps"],
        Setter::Value(|cfg, v| {
            if let Some(n) = parse_capped(&v, MAX_FPS) {
                cfg.fps = if n == 0 { DEFAULT_FPS } else { n };
            }
        }),
    ),
    (
        &["timeout"],
        Setter::Value(|cfg, v| {
            if let Some(n) = parse_capped(&v, MAX_TIMEOUT) {
                cfg.timeout = if n == 0 { DEFAULT_TIMEOUT } else { n };
            }
        }),
    ),
    (
        &["spacing", "letter-spacing", "letter_spacing", "ls"],
        Setter::Value(|cfg, v| {
            if let Some(n) = parse_capped(&v, MAX_LETTER_SPACING) {
                cfg.letter_spacing = n;
            }
        }),
    ),
    (
        &["padding", "pad"],
        Setter::Value(|cfg, v| {
            if let Some(n) = parse_capped(&v, MAX_PADDING) {
                cfg.padding = n;
            }
        }),
    ),
    (
        &["maxlength", "max-length", "max_length", "ml"],
        Setter::Value(|cfg, v| {
            if let Some(n) = parse_capped(&v, MAX_MAX_LENGTH) {
                cfg.max_length = n;
            }
        }),
    ),
];

fn query_setter(key: &str) -> Option<Setter> {
    QUERY_KEYS
        .iter()
        .find(|(names, _)| names.contains(&key))
        .map(|(_, setter)| *setter)
}

fn apply_query(query: &str, cfg: &mut RenderConfig) {
    for pair in query.split('&').take(MAX_QUERY_PAIRS) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(setter) = query_setter(k) else {
            continue;
        };
        let v = clip_value(v);
        match setter {
            Setter::Flag(set) if v.is_empty() => set(cfg, Some(true)),
            Setter::Flag(set) => set(cfg, parse_bool(&v.to_lowercase())),
            Setter::Value(set) if !v.is_empty() => set(cfg, v.to_lowercase()),
            Setter::Value(_) => {}
        }
    }
}

/// Clip a value to `MAX_QUERY_VALUE_LEN` bytes before lowercasing/storing
/// so an attacker can't balloon `font=<megabytes>` into memory.
/// `floor_char_boundary` is unstable — walk back to a UTF-8 boundary.
fn clip_value(v: &str) -> &str {
    let mut end = v.len().min(MAX_QUERY_VALUE_LEN);
    while end > 0 && !v.is_char_boundary(end) {
        end -= 1;
    }
    &v[..end]
}

/// `1|true|yes|on` and `0|false|no|off` (already lowercased); anything else is
/// `None` so the caller leaves the flag as it was.
fn parse_bool(v: &str) -> Option<bool> {
    match v {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Parse a non-negative integer and clamp it to `max`. Values too large for
/// `u64` clamp too, so `?fps=99999999999` means "as fast as allowed" rather
/// than falling back to the default. Non-numbers give `None`.
fn parse_capped<T: Copy + Into<u64> + TryFrom<u64>>(v: &str, max: T) -> Option<T> {
    let n = match v.parse::<u64>() {
        Ok(n) => n,
        Err(e) if *e.kind() == IntErrorKind::PosOverflow => u64::MAX,
        Err(_) => return None,
    };
    T::try_from(n.min(max.into())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> RenderConfig {
        RenderConfig {
            text: s.into(),
            ..Default::default()
        }
    }

    #[test]
    fn single_segment_is_text() {
        assert_eq!(parse("/HELLO", None), text("HELLO"));
    }

    #[test]
    fn single_segment_matching_font_name_is_text() {
        assert_eq!(parse("/block", None), text("block"));
    }

    #[test]
    fn plus_replaced_with_space() {
        assert_eq!(parse("/Hello+World", None), text("Hello World"));
    }

    #[test]
    fn font_directive() {
        assert_eq!(
            parse("/tiny/Hello", None),
            RenderConfig {
                font: "tiny".into(),
                text: "Hello".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn font_directive_with_multiword_text() {
        assert_eq!(
            parse("/block/Hello+World", None),
            RenderConfig {
                font: "block".into(),
                text: "Hello World".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn mode_rainbow() {
        assert_eq!(
            parse("/rainbow/Hi", None),
            RenderConfig {
                mode: Some(Mode::Rainbow),
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn color_directive() {
        assert_eq!(
            parse("/red/Hi", None),
            RenderConfig {
                color: "red".into(),
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn animate_flag_sets_bool() {
        assert_eq!(
            parse("/animate/Hi", None),
            RenderConfig {
                animate: true,
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn once_flag_sets_bool() {
        assert_eq!(
            parse("/once/Hi", None),
            RenderConfig {
                once: true,
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn rainbow_plus_once() {
        assert_eq!(
            parse("/rainbow+once/Hi", None),
            RenderConfig {
                mode: Some(Mode::Rainbow),
                once: true,
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn layout_directives_ignored_silently() {
        for l in ["full", "kern", "smush"] {
            let got = parse(&format!("/{l}/Hi"), None);
            assert_eq!(got.text, "Hi");
            assert_eq!(got.font, DEFAULT_FONT);
        }
    }

    #[test]
    fn width_directive_matches_but_is_ignored() {
        assert_eq!(parse("/w120/Hi", None), text("Hi"));
        assert_eq!(parse("/W80/Hi", None), text("Hi"));
    }

    #[test]
    fn combined_font_mode_animate() {
        assert_eq!(
            parse("/tiny+rainbow+animate/Hello+World", None),
            RenderConfig {
                font: "tiny".into(),
                mode: Some(Mode::Rainbow),
                animate: true,
                text: "Hello World".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn combined_font_width_layout() {
        let got = parse("/tiny+w80+kern/Hi", None);
        assert_eq!(got.font, "tiny");
        assert_eq!(got.text, "Hi");
    }

    #[test]
    fn directives_are_case_insensitive() {
        assert_eq!(
            parse("/TINY+RAINBOW/Hi", None),
            RenderConfig {
                font: "tiny".into(),
                mode: Some(Mode::Rainbow),
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn unknown_first_segment_is_text() {
        assert_eq!(parse("/notathing/Hello", None), text("notathing/Hello"));
    }

    #[test]
    fn unknown_token_with_known_token_still_matches() {
        assert_eq!(
            parse("/tiny+bogus/Hi", None),
            RenderConfig {
                font: "tiny".into(),
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn width_with_non_numeric_is_no_match() {
        assert_eq!(parse("/wfoo/Hi", None), text("wfoo/Hi"));
        assert_eq!(parse("/w/Hi", None), text("w/Hi"));
        assert_eq!(parse("/w-1/Hi", None), text("w-1/Hi"));
        // Past u32::MAX the width fails to parse, so the segment is text.
        assert_eq!(parse("/w99999999999/Hi", None), text("w99999999999/Hi"));
    }

    #[test]
    fn width_zero_is_no_match() {
        assert_eq!(parse("/w0/Hi", None), text("w0/Hi"));
    }

    #[test]
    fn empty_path() {
        assert_eq!(parse("/", None), RenderConfig::default());
    }

    #[test]
    fn query_font_overrides_path_font() {
        assert_eq!(parse("/tiny/Hi", Some("font=block")).font, "block");
    }

    #[test]
    fn query_mode_overrides_path_mode() {
        assert_eq!(
            parse("/rainbow/Hi", Some("mode=fire")).mode,
            Some(Mode::Fire)
        );
    }

    #[test]
    fn query_format_json() {
        assert!(parse("/Hi", Some("format=json")).json);
    }

    #[test]
    fn text_is_truncated_to_max_len() {
        let long: String = "a".repeat(300);
        assert_eq!(
            parse(&format!("/{long}"), None).text.chars().count(),
            MAX_TEXT_LEN
        );
    }

    #[test]
    fn default_font_is_block() {
        assert_eq!(parse("/Hi", None).font, "block");
    }

    #[test]
    fn default_fps_and_timeout() {
        let cfg = parse("/Hi", None);
        assert_eq!(cfg.fps, DEFAULT_FPS);
        assert_eq!(cfg.timeout, DEFAULT_TIMEOUT);
    }

    #[test]
    fn fps_clamped_to_max() {
        assert_eq!(parse("/Hi", Some("fps=9999")).fps, MAX_FPS);
    }

    #[test]
    fn fps_zero_falls_back_to_default() {
        assert_eq!(parse("/Hi", Some("fps=0")).fps, DEFAULT_FPS);
    }

    #[test]
    fn fps_custom_accepted() {
        assert_eq!(parse("/Hi", Some("fps=20")).fps, 20);
    }

    #[test]
    fn timeout_clamped_to_max() {
        assert_eq!(parse("/Hi", Some("timeout=9999")).timeout, MAX_TIMEOUT);
    }

    #[test]
    fn timeout_zero_falls_back_to_default() {
        assert_eq!(parse("/Hi", Some("timeout=0")).timeout, DEFAULT_TIMEOUT);
    }

    #[test]
    fn query_animate_valueless() {
        assert!(parse("/Hi", Some("animate")).animate);
    }

    #[test]
    fn query_once_valueless() {
        assert!(parse("/Hi", Some("once")).once);
    }

    #[test]
    fn should_animate_rainbow_default() {
        assert!(parse("/rainbow/Hi", None).should_animate());
    }

    #[test]
    fn should_animate_fire_default() {
        assert!(parse("/fire/Hi", None).should_animate());
    }

    #[test]
    fn should_not_animate_solid_default() {
        assert!(!parse("/solid/Hi", None).should_animate());
        assert!(!parse("/red/Hi", None).should_animate());
        assert!(!parse("/Hi", None).should_animate());
    }

    #[test]
    fn once_forces_static() {
        assert!(!parse("/rainbow+once/Hi", None).should_animate());
    }

    #[test]
    fn json_forces_static() {
        assert!(!parse("/rainbow/Hi", Some("format=json")).should_animate());
    }

    #[test]
    fn animate_overrides_default() {
        assert!(parse("/solid+animate/Hi", None).should_animate());
    }

    #[test]
    fn preset_directive() {
        assert_eq!(
            parse("/sunset/Hi", None),
            RenderConfig {
                preset: "sunset".into(),
                text: "Hi".into(),
                ..Default::default()
            }
        );
    }

    #[test]
    fn preset_and_bare_color_last_wins() {
        // Grammar-level: classifier assigns both, render_config prefers preset.
        let cfg = parse("/sunset+red/Hi", None);
        assert_eq!(cfg.preset, "sunset");
        assert_eq!(cfg.color, "red");
    }

    #[test]
    fn preset_via_query() {
        assert_eq!(parse("/Hi", Some("preset=neon")).preset, "neon");
    }

    #[test]
    fn percent_encoded_pipe_decodes_to_newline_bar() {
        // `|` is cfonts' line-break directive. Accept `%7C` as equivalent so
        // shells that can't send a literal `|` still get multi-line output.
        assert_eq!(parse("/HELLO%7Cthere", None).text, "HELLO|there");
    }

    #[test]
    fn percent_encoded_space_decodes() {
        assert_eq!(parse("/Hello%20World", None).text, "Hello World");
    }

    #[test]
    fn percent_encoded_in_text_after_directive() {
        assert_eq!(parse("/tiny/HI%7Cthere", None).text, "HI|there");
    }

    #[test]
    fn percent_encoded_plus_stays_a_plus() {
        assert_eq!(parse("/1%2B1+is+2", None).text, "1+1 is 2");
        assert_eq!(parse("/tiny/1%2B1+is+2", None).text, "1+1 is 2");
    }

    #[test]
    fn control_chars_stripped_from_text() {
        // %1B is ESC; raw escapes must not reach cfonts (terminal injection).
        let cfg = parse("/%1B%5B31mPWNED", None);
        assert!(!cfg.text.contains('\x1b'));
        assert!(!cfg.text.chars().any(|c| c.is_control()));
        // BEL, DEL and the C1 controls: U+009B is a one-character CSI.
        assert_eq!(parse("/a%07b%7Fc%C2%9Bd%C2%9De", None).text, "abcde");
    }

    #[test]
    fn bidi_override_stripped_from_text() {
        // U+202E (RLO), for one, flips the visible order of following chars.
        for c in ('\u{202A}'..='\u{202E}')
            .chain('\u{2066}'..='\u{2069}')
            .chain(['\u{FEFF}'])
        {
            let cfg = parse(&format!("/abc{c}def"), None);
            assert_eq!(cfg.text, "abcdef", "{c:?}");
        }
    }

    #[test]
    fn pipe_line_breaks_capped() {
        let many = "a".to_string() + &"|a".repeat(50);
        let cfg = parse(&format!("/{many}"), None);
        let breaks = cfg.text.chars().filter(|c| *c == '|').count();
        assert!(
            breaks <= MAX_LINE_BREAKS,
            "got {breaks} pipes, want <= {MAX_LINE_BREAKS}"
        );
    }

    #[test]
    fn oversize_directive_token_ignored() {
        // A huge non-matching token next to a real one shouldn't alloc the
        // lowercase and shouldn't prevent `tiny` from matching.
        // Just over MAX_TOKEN_LEN — enough to trigger the skip-without-
        // lowercasing path, without pushing the whole URL past MAX_URL_LEN.
        let huge = "z".repeat(MAX_TOKEN_LEN * 4);
        let path = format!("/tiny+{huge}/Hi");
        let cfg = parse(&path, None);
        assert_eq!(cfg.font, "tiny");
        assert_eq!(cfg.text, "Hi");
    }

    #[test]
    fn directive_token_count_capped() {
        // More than MAX_DIRECTIVE_TOKENS junk tokens before a real one —
        // everything past the cap is dropped. Real directive at position
        // MAX_DIRECTIVE_TOKENS+1 should NOT be applied.
        let junk = "bogus+".repeat(MAX_DIRECTIVE_TOKENS);
        let path = format!("/{junk}tiny/Hi");
        let cfg = parse(&path, None);
        assert_eq!(cfg.font, DEFAULT_FONT, "late `tiny` should be dropped");
    }

    #[test]
    fn oversize_query_value_truncated() {
        // `font=<huge>` should never cause megabytes of allocation. We can't
        // easily observe the clip externally, but parsing must not hang or
        // panic and the bogus font falls through as the default name space.
        let huge = "z".repeat(10_000);
        let q = format!("font={huge}");
        let cfg = parse("/Hi", Some(&q));
        assert!(cfg.font.len() <= MAX_QUERY_VALUE_LEN);
    }

    #[test]
    fn query_pair_count_capped() {
        // Past MAX_QUERY_PAIRS we stop reading, so the final `fps=25` is
        // ignored and the default remains.
        let mut q = String::new();
        for _ in 0..MAX_QUERY_PAIRS {
            q.push_str("x=1&");
        }
        q.push_str("fps=25");
        let cfg = parse("/Hi", Some(&q));
        assert_eq!(cfg.fps, DEFAULT_FPS);
    }

    #[test]
    fn oversize_url_truncated_safely() {
        let huge = "a".repeat(MAX_URL_LEN * 4);
        let cfg = parse(&format!("/{huge}"), None);
        assert!(cfg.text.chars().count() <= MAX_TEXT_LEN);
    }

    #[test]
    fn preset_does_not_animate_by_default() {
        assert!(!parse("/sunset/Hi", None).should_animate());
    }

    // Characterisation tests for `apply_query` and `parse_directives`. They
    // pin today's behaviour, quirks included, so refactors can't drift.

    fn q(query: &str) -> RenderConfig {
        parse("/Hi", Some(query))
    }

    #[test]
    fn query_empty_pairs_skipped() {
        assert_eq!(q("&&fps=20&").fps, 20);
        assert_eq!(q("&"), text("Hi"));
    }

    #[test]
    fn query_unknown_keys_ignored() {
        assert_eq!(q("nope=1&nope&=x"), text("Hi"));
    }

    #[test]
    fn query_empty_value_ignored_for_valued_keys() {
        assert_eq!(q("font=&color=&fps=&bg="), text("Hi"));
    }

    #[test]
    fn query_later_pair_wins() {
        assert_eq!(q("font=tiny&font=chrome").font, "chrome");
        assert_eq!(q("fps=5&fps=20").fps, 20);
    }

    #[test]
    fn query_keys_are_case_sensitive() {
        // Current behaviour: upper-case keys are unknown and ignored.
        assert_eq!(q("FONT=tiny&Once"), text("Hi"));
    }

    #[test]
    fn query_values_are_lowercased() {
        let cfg = q("font=TINY&color=Red&preset=NEON&bg=BLUE&mode=RAINBOW");
        assert_eq!(cfg.font, "tiny");
        assert_eq!(cfg.color, "red");
        assert_eq!(cfg.preset, "neon");
        assert_eq!(cfg.background, "blue");
        assert_eq!(cfg.mode, Some(Mode::Rainbow));
    }

    #[test]
    fn query_values_are_not_validated_or_decoded() {
        // Stored as given (lowercased); render rejects unknown names later.
        let cfg = q("font=nofont&color=red%20&preset=nope");
        assert_eq!(cfg.font, "nofont");
        assert_eq!(cfg.color, "red%20");
        assert_eq!(cfg.preset, "nope");
    }

    #[test]
    fn query_value_clipped_on_char_boundary() {
        // 63 ASCII bytes then a 2-byte char straddling the 64-byte cap: the
        // clip walks back so the char is dropped whole.
        let v = "a".repeat(MAX_QUERY_VALUE_LEN - 1) + "é";
        assert_eq!(
            q(&format!("font={v}")).font,
            "a".repeat(MAX_QUERY_VALUE_LEN - 1)
        );
        let v = "a".repeat(MAX_QUERY_VALUE_LEN + 10);
        assert_eq!(
            q(&format!("font={v}")).font,
            "a".repeat(MAX_QUERY_VALUE_LEN)
        );
    }

    #[test]
    fn query_mode_unknown_keeps_path_mode() {
        assert_eq!(
            parse("/rainbow/Hi", Some("mode=nope")).mode,
            Some(Mode::Rainbow)
        );
        assert_eq!(q("mode=nope").mode, None);
        assert_eq!(q("mode=solid").mode, Some(Mode::Solid));
    }

    #[test]
    fn query_format_non_json_is_false() {
        assert!(!q("format=text").json);
        assert!(q("format=JSON").json);
        assert!(!q("format=json&format=text").json);
    }

    #[test]
    fn query_fps_and_timeout_non_numeric_ignored() {
        let cfg = q("fps=fast&timeout=-5");
        assert_eq!(cfg.fps, DEFAULT_FPS);
        assert_eq!(cfg.timeout, DEFAULT_TIMEOUT);
        assert_eq!(q("fps=20&fps=abc").fps, 20);
    }

    #[test]
    fn query_fps_and_timeout_in_range_kept() {
        let cfg = q("fps=1&timeout=1");
        assert_eq!(cfg.fps, 1);
        assert_eq!(cfg.timeout, 1);
        let cfg = q(&format!("fps={MAX_FPS}&timeout={MAX_TIMEOUT}"));
        assert_eq!(cfg.fps, MAX_FPS);
        assert_eq!(cfg.timeout, MAX_TIMEOUT);
    }

    #[test]
    fn query_numeric_overflow_clamps_to_cap() {
        // Values too big for the integer type clamp like any other
        // out-of-range value instead of leaving the default.
        let cfg = q("fps=99999999999&timeout=99999999999");
        assert_eq!(cfg.fps, MAX_FPS);
        assert_eq!(cfg.timeout, MAX_TIMEOUT);
        let huge = "9".repeat(MAX_QUERY_VALUE_LEN);
        let cfg = q(&format!("fps={huge}&timeout={huge}"));
        assert_eq!(cfg.fps, MAX_FPS);
        assert_eq!(cfg.timeout, MAX_TIMEOUT);
        let cfg = q("ls=70000&pad=70000&ml=70000");
        assert_eq!(cfg.letter_spacing, MAX_LETTER_SPACING);
        assert_eq!(cfg.padding, MAX_PADDING);
        assert_eq!(cfg.max_length, MAX_MAX_LENGTH);
    }

    #[test]
    fn query_letter_spacing_aliases() {
        for k in ["spacing", "letter-spacing", "letter_spacing", "ls"] {
            assert_eq!(q(&format!("{k}=3")).letter_spacing, 3, "{k}");
            assert_eq!(q(&format!("{k}=0")).letter_spacing, 0, "{k}");
            assert_eq!(
                q(&format!("{k}=99")).letter_spacing,
                MAX_LETTER_SPACING,
                "{k}"
            );
            assert_eq!(
                q(&format!("{k}=x")).letter_spacing,
                DEFAULT_LETTER_SPACING,
                "{k}"
            );
            assert_eq!(
                q(&format!("{k}=70000")).letter_spacing,
                MAX_LETTER_SPACING,
                "{k}"
            );
        }
    }

    #[test]
    fn query_padding_aliases() {
        for k in ["padding", "pad"] {
            assert_eq!(q(&format!("{k}=5")).padding, 5, "{k}");
            assert_eq!(q(&format!("{k}=0")).padding, 0, "{k}");
            assert_eq!(q(&format!("{k}=99")).padding, MAX_PADDING, "{k}");
            assert_eq!(q(&format!("{k}=x")).padding, DEFAULT_PADDING, "{k}");
            assert_eq!(q(&format!("{k}=70000")).padding, MAX_PADDING, "{k}");
        }
    }

    #[test]
    fn query_max_length_aliases() {
        for k in ["maxlength", "max-length", "max_length", "ml"] {
            assert_eq!(q(&format!("{k}=50")).max_length, 50, "{k}");
            assert_eq!(q(&format!("{k}=999")).max_length, MAX_MAX_LENGTH, "{k}");
            assert_eq!(q(&format!("{k}=x")).max_length, 0, "{k}");
            assert_eq!(q(&format!("{k}=70000")).max_length, MAX_MAX_LENGTH, "{k}");
        }
    }

    #[test]
    fn query_background_aliases() {
        for k in ["bg", "background"] {
            assert_eq!(q(&format!("{k}=red")).background, "red", "{k}");
        }
    }

    #[test]
    fn query_spaceless() {
        assert_eq!(q("spaceless").padding, 0);
        assert_eq!(q("spaceless=").padding, 0);
        assert_eq!(q("spaceless=1").padding, 0);
        assert_eq!(q("spaceless=yes").padding, 0);
        assert_eq!(q("spaceless=maybe").padding, 0);
        assert_eq!(q("spaceless=no").padding, DEFAULT_PADDING);
        assert_eq!(q("spaceless=off").padding, DEFAULT_PADDING);
        assert_eq!(q("spaceless=0").padding, DEFAULT_PADDING);
        assert_eq!(q("spaceless=false").padding, DEFAULT_PADDING);
        assert_eq!(q("spaceless=FALSE").padding, DEFAULT_PADDING);
        // Order matters: a later padding wins over spaceless and vice versa.
        assert_eq!(q("spaceless&padding=4").padding, 4);
        assert_eq!(q("padding=4&spaceless").padding, 0);
    }

    #[test]
    fn query_valued_once_and_animate() {
        for v in ["1", "true", "yes", "on", "TRUE", ""] {
            assert!(q(&format!("once={v}")).once, "once={v}");
            assert!(q(&format!("animate={v}")).should_animate(), "animate={v}");
        }
        for v in ["0", "false", "no", "off", "maybe"] {
            assert!(!q(&format!("once={v}")).once, "once={v}");
            assert!(!q(&format!("animate={v}")).should_animate(), "animate={v}");
        }
    }

    #[test]
    fn query_false_unsets_path_flags() {
        let cfg = parse("/solid+once+animate/Hi", Some("once=0"));
        assert!(cfg.should_animate());
        let cfg = parse("/solid+animate/Hi", Some("animate=false"));
        assert!(!cfg.should_animate());
        let cfg = parse("/once+animate/Hi", Some("once=no&animate=maybe"));
        assert!(
            cfg.should_animate(),
            "unrecognised value leaves the flag alone"
        );
    }

    #[test]
    fn query_animate_false_stops_default_animation() {
        for m in ["rainbow", "fire"] {
            assert!(!parse(&format!("/{m}/Hi"), Some("animate=0")).should_animate());
            assert!(parse(&format!("/{m}/Hi"), Some("animate=maybe")).should_animate());
        }
    }

    #[test]
    fn spaceless_directive_zeroes_padding() {
        assert_eq!(
            parse("/spaceless/Hi", None),
            RenderConfig {
                padding: 0,
                text: "Hi".into(),
                ..Default::default()
            }
        );
        assert_eq!(parse("/spaceless/Hi", Some("pad=3")).padding, 3);
    }
}
