// shout.sh — curl-friendly ANSI banner service
// Copyright (C) 2026 Ryan Lewis
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! SGR-aware scanner over cfonts output.
//!
//! cfonts emits three cell shapes (see spike-findings.md):
//!   - `\x1b[31m...\x1b[39m`              16-color runs (solid mode)
//!   - `\x1b[38;2;R;G;Bm.\x1b[39m`        truecolor per-char (gradient mode)
//!   - bare glyphs (box-drawing chars in solid mode, spaces everywhere)
//!
//! Rows are delimited by `\n`. Columns advance one per char (cfonts is
//! monospace); we do not special-case width — wide glyphs aren't in use.

pub type Rgb = (u8, u8, u8);

pub mod ansi {
    pub const HIDE_CURSOR: &str = "\x1b[?25l";
    pub const SHOW_CURSOR: &str = "\x1b[?25h";
    pub const CLEAR_SCREEN: &str = "\x1b[2J";
    pub const CURSOR_HOME: &str = "\x1b[H";
    pub const SGR_RESET: &str = "\x1b[0m";
    pub const FG_DEFAULT: &str = "\x1b[39m";
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub rgb: Option<Rgb>,
    pub row: u16,
    pub col: u16,
}

/// Parse cfonts output into a flat vec of cells (one per visible char).
/// Newlines are dropped from the output but advance `row`.
pub fn parse(input: &str) -> Vec<Cell> {
    let mut cells = Vec::with_capacity(input.len());
    let mut cur: Option<Rgb> = None;
    let mut row: u16 = 0;
    let mut col: u16 = 0;
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\x1b' && chars.get(i + 1) == Some(&'[') {
            // scan params until a letter terminator
            let mut j = i + 2;
            while j < chars.len() && !chars[j].is_ascii_alphabetic() {
                j += 1;
            }
            if j < chars.len() {
                let term = chars[j];
                let params: String = chars[i + 2..j].iter().collect();
                if term == 'm' {
                    apply_sgr(&params, &mut cur);
                }
                i = j + 1;
                continue;
            } else {
                // unterminated; treat rest as literal
                i += 1;
                continue;
            }
        }
        if c == '\n' {
            row += 1;
            col = 0;
            i += 1;
            continue;
        }
        cells.push(Cell {
            ch: c,
            rgb: cur,
            row,
            col,
        });
        col += 1;
        i += 1;
    }
    cells
}

fn apply_sgr(params: &str, cur: &mut Option<Rgb>) {
    // Accept empty "" as reset (per ECMA-48: CSI m == CSI 0 m).
    if params.is_empty() {
        *cur = None;
        return;
    }
    let parts: Vec<&str> = params.split(';').collect();
    let mut k = 0;
    while k < parts.len() {
        let n: u16 = parts[k].parse().unwrap_or(0);
        match n {
            0 | 39 => {
                *cur = None;
                k += 1;
            }
            38 | 48 | 58 => {
                // Extended colour: fg (38), bg (48) or underline (58), as
                // `;2;R;G;B` (truecolor) or `;5;N` (256-colour). Cells carry
                // only the fg, but every form consumes its sub-params so
                // they aren't read as SGR codes of their own. A short or
                // unknown form takes the rest of the params with it.
                let submode = parts.get(k + 1).and_then(|s| s.parse::<u16>().ok());
                match submode {
                    Some(2) if parts.len() >= k + 5 => {
                        if n == 38 {
                            let r = parts[k + 2].parse().unwrap_or(0);
                            let g = parts[k + 3].parse().unwrap_or(0);
                            let b = parts[k + 4].parse().unwrap_or(0);
                            *cur = Some((r, g, b));
                        }
                        k += 5;
                    }
                    Some(5) if parts.len() >= k + 3 => k += 3,
                    _ => k = parts.len(),
                }
            }
            30..=37 => {
                *cur = Some(ansi16_rgb(n - 30, false));
                k += 1;
            }
            90..=97 => {
                *cur = Some(ansi16_rgb(n - 90, true));
                k += 1;
            }
            _ => k += 1,
        }
    }
}

fn ansi16_rgb(idx: u16, bright: bool) -> Rgb {
    // xterm-like palette.
    const NORMAL: [Rgb; 8] = [
        (0, 0, 0),
        (170, 0, 0),
        (0, 170, 0),
        (170, 85, 0),
        (0, 0, 170),
        (170, 0, 170),
        (0, 170, 170),
        (170, 170, 170),
    ];
    const BRIGHT: [Rgb; 8] = [
        (85, 85, 85),
        (255, 85, 85),
        (85, 255, 85),
        (255, 255, 85),
        (85, 85, 255),
        (255, 85, 255),
        (85, 255, 255),
        (255, 255, 255),
    ];
    if bright {
        BRIGHT[idx as usize]
    } else {
        NORMAL[idx as usize]
    }
}

/// Count rows spanned by the cell grid. 0 if empty.
pub fn row_count(cells: &[Cell]) -> u16 {
    cells.last().map(|c| c.row + 1).unwrap_or(0)
}

/// Most bytes `emit_with` writes for a grid. Under `Rainbow` and `Fire`
/// almost every cell opens a new run, so the worst cell is a close, a
/// truecolor open at three digits per channel, and a 4-byte char. Each row
/// adds a close and a `\n`.
pub fn emit_capacity(cells: &[Cell]) -> usize {
    const OPEN: usize = TRUECOLOR_PREFIX.len() + "255;255;255m".len();
    const CLOSE: usize = ansi::FG_DEFAULT.len();
    let rows = usize::from(row_count(cells));
    cells.len() * (CLOSE + OPEN + 4) + rows * (CLOSE + 1)
}

/// Emit a frame into `out`: `\n`-separated rows, coalesced SGR runs, bare
/// chars passed through. `color_of` supplies the RGB for each cell — use
/// `|c| c.rgb` for a faithful re-emit, or a shader closure to recolor
/// per-frame without allocating an intermediate cell grid.
pub fn emit_with<F>(cells: &[Cell], color_of: F, out: &mut String)
where
    F: Fn(&Cell) -> Option<Rgb>,
{
    if cells.is_empty() {
        return;
    }
    let rows = row_count(cells);
    let mut idx = 0;
    for row in 0..rows {
        let mut open: Option<Rgb> = None;
        while idx < cells.len() && cells[idx].row == row {
            let cell = &cells[idx];
            let rgb = color_of(cell);
            match (open, rgb) {
                (Some(o), Some(c)) if o == c => {
                    out.push(cell.ch);
                }
                (_, Some(c)) => {
                    if open.is_some() {
                        out.push_str(ansi::FG_DEFAULT);
                    }
                    push_truecolor(out, c);
                    out.push(cell.ch);
                    open = Some(c);
                }
                (Some(_), None) => {
                    out.push_str(ansi::FG_DEFAULT);
                    open = None;
                    out.push(cell.ch);
                }
                (None, None) => {
                    out.push(cell.ch);
                }
            }
            idx += 1;
        }
        if open.is_some() {
            out.push_str(ansi::FG_DEFAULT);
        }
        if row + 1 < rows {
            out.push('\n');
        }
    }
}

const TRUECOLOR_PREFIX: &str = "\x1b[38;2;";

/// Push `\x1b[38;2;R;G;Bm`. Same bytes as `write!`, without going
/// through `fmt` for each of the three channels.
fn push_truecolor(out: &mut String, (r, g, b): Rgb) {
    out.push_str(TRUECOLOR_PREFIX);
    push_u8(out, r);
    out.push(';');
    push_u8(out, g);
    out.push(';');
    push_u8(out, b);
    out.push('m');
}

/// Push `n` in decimal, no padding.
fn push_u8(out: &mut String, n: u8) {
    if n >= 100 {
        out.push(char::from(b'0' + n / 100));
    }
    if n >= 10 {
        out.push(char::from(b'0' + n / 10 % 10));
    }
    out.push(char::from(b'0' + n % 10));
}

pub fn emit(cells: &[Cell]) -> String {
    let mut out = String::with_capacity(emit_capacity(cells));
    emit_with(cells, |c| c.rgb, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_bare_chars() {
        let cells = parse("ab\nc");
        assert_eq!(cells.len(), 3);
        assert_eq!(
            cells[0],
            Cell {
                ch: 'a',
                rgb: None,
                row: 0,
                col: 0
            }
        );
        assert_eq!(
            cells[1],
            Cell {
                ch: 'b',
                rgb: None,
                row: 0,
                col: 1
            }
        );
        assert_eq!(
            cells[2],
            Cell {
                ch: 'c',
                rgb: None,
                row: 1,
                col: 0
            }
        );
    }

    #[test]
    fn parse_16color_run() {
        let cells = parse("\x1b[31mAB\x1b[39mC");
        assert_eq!(cells.len(), 3);
        assert_eq!(cells[0].rgb, Some((170, 0, 0)));
        assert_eq!(cells[1].rgb, Some((170, 0, 0)));
        assert_eq!(cells[2].rgb, None);
    }

    #[test]
    fn parse_truecolor_per_char() {
        let cells = parse("\x1b[38;2;1;2;3m█\x1b[39m\x1b[38;2;4;5;6m╗\x1b[39m");
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0].rgb, Some((1, 2, 3)));
        assert_eq!(cells[0].ch, '█');
        assert_eq!(cells[1].rgb, Some((4, 5, 6)));
        assert_eq!(cells[1].ch, '╗');
    }

    #[test]
    fn parse_mixed_colored_and_bare() {
        let cells = parse("\x1b[31m██\x1b[39m╗");
        assert_eq!(cells[0].rgb, Some((170, 0, 0)));
        assert_eq!(cells[1].rgb, Some((170, 0, 0)));
        assert_eq!(cells[2].rgb, None);
        assert_eq!(cells[2].ch, '╗');
    }

    #[test]
    fn rows_tracked() {
        let cells = parse("ab\ncd");
        assert_eq!(cells[0].row, 0);
        assert_eq!(cells[2].row, 1);
        assert_eq!(cells[2].col, 0);
        assert_eq!(cells[3].col, 1);
    }

    #[test]
    fn emit_roundtrips_truecolor() {
        let input = "\x1b[38;2;10;20;30m█\x1b[39m\x1b[38;2;40;50;60m█\x1b[39m";
        let cells = parse(input);
        let out = emit(&cells);
        // same semantic content (may coalesce vs not), reparse must match
        let back = parse(&out);
        assert_eq!(back, cells);
    }

    #[test]
    fn emit_coalesces_runs() {
        let input = "\x1b[38;2;1;2;3m█\x1b[39m\x1b[38;2;1;2;3m█\x1b[39m";
        let cells = parse(input);
        let out = emit(&cells);
        // should open once and close once
        assert_eq!(out.matches("\x1b[38;2;1;2;3m").count(), 1);
        assert_eq!(out.matches("\x1b[39m").count(), 1);
    }

    #[test]
    fn emit_handles_bare_and_colored_mixed() {
        let input = "\x1b[31m█\x1b[39m╗\x1b[31m█\x1b[39m";
        let cells = parse(input);
        let out = emit(&cells);
        let back = parse(&out);
        assert_eq!(back, cells);
    }

    #[test]
    fn emit_preserves_row_count() {
        let input = "a\nb\nc";
        let cells = parse(input);
        let out = emit(&cells);
        assert_eq!(out.lines().count(), 3);
        assert_eq!(row_count(&cells), 3);
    }

    #[test]
    fn reset_0_closes_color() {
        let cells = parse("\x1b[31mA\x1b[0mB");
        assert_eq!(cells[0].rgb, Some((170, 0, 0)));
        assert_eq!(cells[1].rgb, None);
    }

    #[test]
    fn unknown_sgr_ignored() {
        let cells = parse("\x1b[1mA\x1b[22mB");
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0].rgb, None);
    }

    #[test]
    fn push_truecolor_matches_format() {
        for n in 0..=255u8 {
            let rgb = (n, 255 - n, n / 2);
            let mut out = String::new();
            push_truecolor(&mut out, rgb);
            assert_eq!(out, format!("\x1b[38;2;{};{};{}m", rgb.0, rgb.1, rgb.2));
        }
    }

    #[test]
    fn empty_input() {
        assert_eq!(parse("").len(), 0);
        assert_eq!(emit(&[]), "");
    }

    fn rgbs(input: &str) -> Vec<Option<Rgb>> {
        parse(input).iter().map(|c| c.rgb).collect()
    }

    fn chars(cells: &[Cell]) -> String {
        cells.iter().map(|c| c.ch).collect()
    }

    #[test]
    fn non_sgr_csi_is_skipped_and_keeps_colour() {
        let cells = parse("\x1b[31mA\x1b[2KB");
        assert_eq!(chars(&cells), "AB");
        assert_eq!(cells[1].rgb, Some((170, 0, 0)));
        assert_eq!(cells[1].col, 1);
    }

    #[test]
    fn unterminated_csi_drops_esc_and_keeps_rest_literal() {
        let cells = parse("A\x1b[12");
        assert_eq!(chars(&cells), "A[12");
        assert_eq!(cells[1].col, 1);
    }

    #[test]
    fn esc_without_bracket_is_a_cell() {
        assert_eq!(chars(&parse("\x1bA")), "\x1bA");
    }

    #[test]
    fn empty_params_reset() {
        assert_eq!(rgbs("\x1b[31mA\x1b[mB"), [Some((170, 0, 0)), None]);
    }

    #[test]
    fn sgr_39_resets_mid_sequence() {
        assert_eq!(rgbs("\x1b[31;39mA"), [None]);
    }

    #[test]
    fn non_numeric_param_reads_as_reset() {
        assert_eq!(rgbs("\x1b[31mA\x1b[?mB"), [Some((170, 0, 0)), None]);
        assert_eq!(rgbs("\x1b[31;?mA"), [None]);
    }

    #[test]
    fn compound_params_apply_in_order() {
        assert_eq!(rgbs("\x1b[1;31mA"), [Some((170, 0, 0))]);
        assert_eq!(rgbs("\x1b[31;94mA"), [Some((85, 85, 255))]);
    }

    #[test]
    fn ansi16_normal_palette() {
        let want = [
            (0, 0, 0),
            (170, 0, 0),
            (0, 170, 0),
            (170, 85, 0),
            (0, 0, 170),
            (170, 0, 170),
            (0, 170, 170),
            (170, 170, 170),
        ];
        for (i, rgb) in want.into_iter().enumerate() {
            assert_eq!(rgbs(&format!("\x1b[{}mA", 30 + i)), [Some(rgb)], "{i}");
        }
    }

    #[test]
    fn ansi16_bright_palette() {
        let want = [
            (85, 85, 85),
            (255, 85, 85),
            (85, 255, 85),
            (255, 255, 85),
            (85, 85, 255),
            (255, 85, 255),
            (85, 255, 255),
            (255, 255, 255),
        ];
        for (i, rgb) in want.into_iter().enumerate() {
            assert_eq!(rgbs(&format!("\x1b[{}mA", 90 + i)), [Some(rgb)], "{i}");
        }
    }

    #[test]
    fn sgr_outside_fg_ranges_ignored() {
        for n in [1, 29, 38, 40, 49, 89, 98, 107] {
            assert_eq!(
                rgbs(&format!("\x1b[31m\x1b[{n}mA")),
                [Some((170, 0, 0))],
                "{n}"
            );
        }
    }

    #[test]
    fn fg_256_colour_is_ignored_and_consumes_index() {
        // 38;5;N is skipped whole: the 32 is not read as green.
        assert_eq!(rgbs("\x1b[31m\x1b[38;5;32mA"), [Some((170, 0, 0))]);
    }

    #[test]
    fn truncated_or_unknown_extended_colour_consumes_the_rest() {
        // Too few parts for the submode, or a submode we don't know: the
        // rest of the params belong to it, and none is read as its own
        // SGR code. The current colour is left alone.
        for seq in [
            "38;2;0;31",
            "48;2;0;31",
            "58;2;0;31",
            "38;5",
            "38;3;0;0;31;0",
            "48;4;0;0;31;0",
            "38;1;31",
            "38;;31",
        ] {
            assert_eq!(
                rgbs(&format!("\x1b[32m\x1b[{seq}mA")),
                [Some((0, 170, 0))],
                "{seq}"
            );
        }
        assert_eq!(rgbs("\x1b[38;2;1;2mA"), [None]);
        assert_eq!(rgbs("\x1b[31m\x1b[38mA"), [Some((170, 0, 0))]);
        assert_eq!(rgbs("\x1b[31m\x1b[38;5mA"), [Some((170, 0, 0))]);
    }

    #[test]
    fn bg_and_underline_sub_params_are_not_read_as_fg() {
        // 48 (background) and 58 (underline) take the same sub-params as
        // 38. Cells don't carry those colours, and their sub-params must
        // not leak into the foreground.
        assert_eq!(rgbs("\x1b[48;2;0;0;31mA"), [None]);
        assert_eq!(rgbs("\x1b[32m\x1b[48;2;0;0;31mA"), [Some((0, 170, 0))]);
        assert_eq!(rgbs("\x1b[48;5;31mA"), [None]);
        assert_eq!(rgbs("\x1b[48;2;1;2;3;31mA"), [Some((170, 0, 0))]);
        assert_eq!(rgbs("\x1b[48;5;0;38;2;4;5;6mA"), [Some((4, 5, 6))]);
        assert_eq!(rgbs("\x1b[32m\x1b[58;2;0;0;31mA"), [Some((0, 170, 0))]);
        assert_eq!(rgbs("\x1b[32m\x1b[58;5;31mA"), [Some((0, 170, 0))]);
    }

    #[test]
    fn truecolor_bad_channel_reads_as_zero() {
        assert_eq!(rgbs("\x1b[38;2;?;300;7mA"), [Some((0, 0, 7))]);
    }

    #[test]
    fn row_count_is_last_cell_row_plus_one() {
        assert_eq!(row_count(&[]), 0);
        assert_eq!(row_count(&parse("a")), 1);
        assert_eq!(row_count(&parse("\n\na")), 3);
        // Trailing newlines leave no cells, so their rows are not counted.
        assert_eq!(row_count(&parse("a\n\n")), 1);
        assert_eq!(row_count(&parse("\n\n")), 0);
    }

    #[test]
    fn emit_keeps_leading_and_inner_blank_rows_drops_trailing() {
        assert_eq!(emit(&parse("\na\n\nb")), "\na\n\nb");
        assert_eq!(emit(&parse("a\n\n")), "a");
    }

    #[test]
    fn emit_closes_run_before_bare_cell() {
        let out = emit(&parse("\x1b[31mAB\x1b[39mC\x1b[31mD"));
        assert_eq!(
            out,
            "\x1b[38;2;170;0;0mAB\x1b[39mC\x1b[38;2;170;0;0mD\x1b[39m"
        );
    }

    #[test]
    fn emit_switches_colour_and_closes_each_row() {
        let out = emit(&parse("\x1b[31mA\x1b[32mB\nC"));
        assert_eq!(
            out,
            "\x1b[38;2;170;0;0mA\x1b[39m\x1b[38;2;0;170;0mB\x1b[39m\n\x1b[38;2;0;170;0mC\x1b[39m"
        );
    }

    #[test]
    fn emit_with_uses_closure_and_appends() {
        let cells = parse("ab\nc");
        let mut out = String::from(">");
        emit_with(&cells, |c| (c.col == 0).then_some((1, 2, 3)), &mut out);
        assert_eq!(
            out,
            ">\x1b[38;2;1;2;3ma\x1b[39mb\n\x1b[38;2;1;2;3mc\x1b[39m"
        );
    }

    #[test]
    fn emit_with_empty_writes_nothing() {
        let mut out = String::from("x");
        emit_with(&[], |c| c.rgb, &mut out);
        assert_eq!(out, "x");
    }
}
