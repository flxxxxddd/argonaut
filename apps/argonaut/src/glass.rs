//! The letters of a terminal. Every one stands in its own cell, whatever font it is from, so tables and frames stay
//! whole; the grounds are drawn first, then what is picked and the cursor, and the letters over them.
use std::sync::Arc;

use argonaut_client::protocol::Screen;
use argonaut_ui::{look, look::Look};
use gpui::*;
use serde_json::Value;
use unicode_width::UnicodeWidthChar;

const DYE: [&str; 16] = [
    "#5b6078", "#e06c75", "#7fbf7f", "#d9b36c", "#6fa8dc", "#c792ea", "#62b8b8", "#c8ccd4",
    "#7a8099", "#f28b93", "#a0d8a0", "#f0cf8e", "#93c2f0", "#dcb2f5", "#8bd5d5", "#ffffff",
];
/// A number is one of the sixteen, a text is a colour of its own.
fn ink(c: &Value, l: &Look) -> Option<Hsla> {
    let c = match c {
        Value::Number(n) => {
            let c = look::hex(DYE.get(n.as_u64()? as usize)?)?;
            // the theme decides the plain colours: on a light one the bright ones are darker
            if l.dark {
                c
            } else {
                look::lighter(c, 1. / 1.7)
            }
        }
        Value::String(s) => look::hex(s)?,
        _ => return None,
    };
    Some(c)
}
fn cells(c: char) -> usize {
    c.width().unwrap_or(0)
}
/// So many cells a text needs.
pub fn wide(text: &str) -> usize {
    text.chars().map(cells).sum()
}
/// What stands between two places of a row.
pub fn part(row: &str, from: usize, to: usize) -> String {
    let mut at = 0;
    row.chars()
        .filter(|c| {
            let here = at;
            at += cells(*c);
            here >= from && here < to
        })
        .collect()
}
/// From where to where the word under this cell goes.
pub fn word(row: &str, cell: usize) -> (usize, usize) {
    let ends = |c: char| c.is_whitespace() || "\"'`()[]{}<>|,;│".contains(c);
    let (mut at, mut from) = (0, 0);
    for c in row.chars() {
        let next = at + cells(c);
        if ends(c) {
            if at > cell {
                return (from, at);
            }
            if next > cell {
                return (at, next);
            }
            from = next
        }
        at = next
    }
    if cell < at { (from, at) } else { (cell, cell) }
}

fn mono(l: &Look) -> Font {
    Font {
        // two letters never become one
        features: FontFeatures::disable_ligatures(),
        ..font(l.mono.clone())
    }
}
/// How large one cell is. It is as high as the font, so that frames have no gaps.
pub fn letter(l: &Look, size: Pixels, window: &Window) -> Size<Pixels> {
    let t = window.text_system();
    let id = t.resolve_font(&mono(l));
    let width = t.advance(id, size, 'M').map_or(size * 0.6, |a| a.width);
    let high = (t.ascent(id, size) + t.descent(id, size).abs()).max(size * 1.2);
    // whole points of the screen: nothing shines through between two
    let scale = window.scale_factor();
    let whole = |p: Pixels| px((f32::from(p) * scale).round().max(1.) / scale);
    gpui::size(whole(width), whole(high))
}

pub struct Glass {
    pub screen: Option<Arc<Screen>>,
    pub look: Look,
    /// what is behind them
    pub ground: Hsla,
    pub size: Pixels,
    pub letter: Size<Pixels>,
    /// the row and the column, also between two while it glides
    pub cursor: Option<(f32, f32)>,
    pub focused: bool,
    pub picked: Option<((u64, usize), (u64, usize))>,
}
/// Letters that follow each other in cells of the same width.
struct Piece {
    at: usize,
    end: usize,
    /// one letter of two cells
    double: bool,
    row: usize,
    text: String,
    runs: Vec<TextRun>,
}
impl Glass {
    pub fn paint(&self, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some(screen) = &self.screen else { return };
        let (l, cell) = (&self.look, self.letter);
        let at = |row: f32, col: f32| b.origin + point(cell.width * col, cell.height * row);
        let fills = |window: &mut Window, row: usize, from: usize, to: usize, c: Hsla| {
            let size = size(cell.width * (to - from) as f32, cell.height);
            window.paint_quad(fill(Bounds::new(at(row as f32, from as f32), size), c))
        };
        let ground = look::tint(l.bg, self.ground).alpha(1.);
        let plain = mono(l);
        let mut pieces: Vec<Piece> = vec![];
        for (row, line) in screen.lines.iter().enumerate() {
            let mut col = 0;
            for c in line.iter().filter(|c| !c.t.is_empty()) {
                // the engine has changed the two for one that is the other way round
                let back = c.s & 4 != 0;
                let under = ink(&c.b, l).or(back.then_some(l.fg));
                // the first colour is a grey that can be read, but on another one it is black
                let black = under.is_some() && (c.f == 0 || back && c.f.is_null());
                let fore = match ink(&c.f, l) {
                    _ if black => ground,
                    c => c.unwrap_or(l.fg),
                };
                let run = TextRun {
                    len: 0,
                    font: Font {
                        weight: if c.s & 1 != 0 {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        },
                        ..plain.clone()
                    },
                    color: fore,
                    background_color: None,
                    underline: (c.s & 2 != 0).then(|| UnderlineStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                    strikethrough: None,
                };
                let first = col;
                let mut joins = false;
                for ch in c.t.chars() {
                    let w = cells(ch);
                    // one of two cells stands alone, and what comes after it begins anew
                    let goes_on = pieces.last().is_some_and(|p| {
                        p.row == row && p.end == col && (w == 0 || w == 1 && !p.double)
                    });
                    if !goes_on {
                        pieces.push(Piece {
                            at: col,
                            end: col,
                            double: w > 1,
                            row,
                            text: String::new(),
                            runs: vec![],
                        });
                        joins = false
                    }
                    let p = pieces.last_mut().expect("one was put there");
                    if !joins {
                        p.runs.push(run.clone());
                        joins = true
                    }
                    p.text.push(ch);
                    p.runs.last_mut().expect("the same").len += ch.len_utf8();
                    col += w;
                    p.end = col
                }
                if let Some(c) = under {
                    fills(window, row, first, col, c)
                }
            }
        }
        if let Some((a, z)) = self.picked {
            for row in 0..screen.rows.max(screen.lines.len() as u64) {
                let n = screen.top + row;
                if n < a.0 || n > z.0 {
                    continue;
                }
                let from = if n == a.0 { a.1 } else { 0 };
                let to = if n == z.0 { z.1 } else { screen.cols as usize };
                if from < to {
                    fills(window, row as usize, from, to, l.accent.alpha(0.3))
                }
            }
        }
        if let Some((row, col)) = self.cursor {
            let here = Bounds::new(at(row, col), cell);
            window.paint_quad(if self.focused {
                fill(here, l.accent.alpha(0.6)).corner_radii(px(2.))
            } else {
                outline(here, l.accent.alpha(0.5), BorderStyle::Solid).corner_radii(px(2.))
            })
        }
        for p in pieces {
            if p.text.trim().is_empty() && p.runs.iter().all(|r| r.underline.is_none()) {
                continue;
            }
            let line = window.text_system().shape_line(
                p.text.into(),
                self.size,
                &p.runs,
                (!p.double).then_some(cell.width),
            );
            let _ = line.paint(
                at(p.row as f32, p.at as f32),
                cell.height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_cell_is_found_in_a_row() {
        assert_eq!(wide("a日b"), 4);
        assert_eq!(part("a日b", 1, 3), "日");
        assert_eq!(part("plain", 1, 99), "lain");
    }
    #[test]
    fn a_word_goes_to_its_ends() {
        let row = "ls 'src/main.rs' | wc";
        assert_eq!(word(row, 0), (0, 2));
        assert_eq!(word(row, 7), (4, 15));
        assert_eq!(word(row, 20), (19, 21));
        assert_eq!(word(row, 2), (2, 3));
        assert_eq!(word(row, 60), (60, 60));
    }
}
