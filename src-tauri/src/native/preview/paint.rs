//! Colors and change ribbons adapted from Winc v0.1.970, Copyright 2026
//! Chenyme and DEEIX AI, Apache-2.0. SourceNeo clips each curve to the
//! current CPUI list row. See licenses/Winc-NOTICE.txt.
use super::*;
use std::ops::Range;

pub const MAP_WIDTH: f32 = 8.;

#[derive(Clone, Copy)]
struct Ink {
    base: Color,
    fill: Color,
    word: Color,
    border: Color,
    stripe: Color,
    text: Color,
}

impl Ink {
    fn new(t: &Theme, tone: Option<Tone>) -> Self {
        let dark = t.is_dark();
        let base = Color::hex(if dark { 0x1b1e24 } else { 0xfbfbfc });
        let text = match (tone, dark) {
            (Some(Tone::Insert), false) => Color::hex(0x16805f),
            (Some(Tone::Insert), true) => Color::hex(0x5fbfa0),
            (Some(Tone::Remove), false) => Color::hex(0x70737d),
            (Some(Tone::Remove), true) => Color::hex(0x9da1a8),
            (Some(Tone::Modify), false) => Color::hex(0x2b66d2),
            (Some(Tone::Modify), true) => Color::hex(0x72a7ec),
            (Some(Tone::Fold), _) => t.muted_foreground,
            (None, _) => base,
        };
        let mix = |light, night| base.mix(text, if dark { night } else { light });
        Self {
            base,
            text,
            fill: if tone == Some(Tone::Fold) {
                mix(0.08, 0.10)
            } else {
                mix(0.16, 0.21)
            },
            word: mix(0.30, 0.36),
            border: mix(0.42, 0.46),
            stripe: mix(0.62, 0.75),
        }
    }
}

// A single logical insertion point can touch both adjacent rows. Keep
// it visible even when it falls at the very bottom of the shorter file.
pub struct Cell<'a> {
    pub side: usize,
    pub row: usize,
    pub split: bool,
    pub block: Option<&'a Block>,
    pub seam: Option<Tone>,
    pub number_width: f32,
    pub focused: bool,
}

impl Cell<'_> {
    pub fn gutter(&self, line: &Line) -> f32 {
        if matches!(line.kind, Kind::Hunk | Kind::Note) || (self.split && self.side == 0) {
            10.
        } else if self.split || line.kind == Kind::Plain {
            self.number_width + 10.
        } else {
            self.number_width * 2. + 14.
        }
    }

    fn seam(&self, p: &mut Painter<'_>) {
        if let Some(tone) = self.seam {
            let ink = Ink::new(p.theme(), Some(tone));
            p.rect(Rect::new(0., 0., p.size().0, 1.5), ink.stripe);
        }
    }

    pub fn empty(&self, p: &mut Painter<'_>) {
        let (w, h) = p.size();
        p.rect(Rect::new(0., 0., w, h), Ink::new(p.theme(), None).base);
        self.seam(p);
    }

    pub fn draw(
        &self,
        p: &mut Painter<'_>,
        line: &Line,
        left: f32,
        selection: Option<Range<usize>>,
    ) -> f32 {
        let t = *p.theme();
        let (w, h) = p.size();
        let tone = if self.split {
            self.block.map(|b| b.tone)
        } else {
            match line.kind {
                Kind::Add => Some(Tone::Insert),
                Kind::Delete => Some(Tone::Remove),
                _ => None,
            }
        };
        let ink = Ink::new(&t, tone);
        let meta = matches!(line.kind, Kind::Hunk | Kind::Note);
        let bg = if meta { t.muted } else { ink.fill };
        p.rect(Rect::new(0., 0., w, h), bg);
        let gutter = self.gutter(line);
        let x = gutter - left;
        let color = match line.kind {
            Kind::Hunk => t.accent,
            Kind::Note => t.muted_foreground,
            _ => t.foreground,
        };
        let mut mark = |range: &Range<usize>, color| {
            let start = x + p.measure(FONT, &line.text[..range.start]);
            let end = x + p.measure(FONT, &line.text[..range.end]);
            p.rounded(Rect::new(start, 1., end - start, h - 2.), 2., color);
        };
        for range in &line.marks {
            mark(range, ink.word);
        }
        if let Some(range) = selection {
            mark(&range, bg.mix(t.accent, 0.40));
        }
        p.text(FONT, (x, 2.), &line.text, color);
        let mut needed = gutter + p.measure(FONT, &line.text) + 10.;
        if !meta {
            let left_column = self.split && self.side == 0;
            let width = self.number_width;
            let (start, size) = if left_column {
                needed += width;
                (w - width, width)
            } else {
                (0., gutter - 6.)
            };
            p.rect(Rect::new(start, 0., size, h), bg);
            let number_color = if tone.is_some() {
                ink.text
            } else {
                t.muted_foreground
            };
            let mut number = |end: f32, value: Option<usize>| {
                if let Some(n) = value {
                    let font = Font::mono(10.5);
                    let text = n.to_string();
                    let at = end - p.measure(font, &text);
                    p.text(font, (at, 3.), text, number_color);
                }
            };
            if self.split {
                number(
                    start + width - 7.,
                    if left_column { line.old } else { line.new },
                );
                if let Some(b) = self.block {
                    let stripe = if left_column { w - 3. } else { 0. };
                    p.rect(Rect::new(stripe, 0., 3., h), ink.stripe);
                    if self.row == b.sides[self.side].start {
                        p.rect(Rect::new(0., 0., w, 1.), ink.border);
                    }
                    if self.row + 1 == b.sides[self.side].end {
                        p.rect(Rect::new(0., h - 1., w, 1.), ink.border);
                    }
                }
            } else if line.kind == Kind::Plain {
                number(width - 5., line.new);
            } else {
                number(width - 5., line.old);
                number(width * 2. - 5., line.new);
                if tone.is_some() {
                    p.text(
                        Font::mono(11.),
                        (gutter - 15., 2.5),
                        if line.kind == Kind::Add { "+" } else { "−" },
                        ink.text,
                    );
                }
            }
        }
        if self.focused {
            let edge = if self.split && self.side == 1 {
                w - 3.
            } else {
                0.
            };
            p.rect(Rect::new(edge, 0., 3., h), ink.text);
        }
        self.seam(p);
        needed
    }
}

pub fn fold(p: &mut Painter<'_>, title: &str) {
    let (w, h) = p.size();
    let ink = Ink::new(p.theme(), Some(Tone::Fold));
    let fg = if p.response().hovered() {
        p.theme().accent
    } else {
        ink.text
    };
    p.rect(Rect::new(0., 0., w, h), ink.fill);
    let font = Font::ui(11.);
    let title = fit(p, font, title, w - 12.);
    p.text(font, ((w - p.measure(font, &title)) / 2., 2.5), title, fg);
}

pub fn connector(p: &mut Painter<'_>, view: &diff::Split, rows: [usize; 2]) {
    let (w, h) = p.size();
    if w <= 0. || h <= 0. {
        return;
    }
    let base = Ink::new(p.theme(), None).base;
    p.rect(
        Rect::new(0., 0., w, h),
        base.mix(p.theme().muted_foreground, 0.045),
    );
    if view.rows.iter().any(Vec::is_empty) {
        return;
    }
    let first = view
        .blocks
        .partition_point(|b| b.sides[0].end <= rows[0] && b.sides[1].end <= rows[1]);
    for block in &view.blocks[first..] {
        let [a, b] = &block.sides;
        if a.start > rows[0] && b.start > rows[1] {
            break;
        }
        let ink = Ink::new(p.theme(), Some(block.tone));
        let top = [
            (a.start as f32 - rows[0] as f32) * h,
            (b.start as f32 - rows[1] as f32) * h,
        ];
        let end = [
            (a.end as f32 - rows[0] as f32) * h,
            (b.end as f32 - rows[1] as f32) * h,
        ];
        let border = block.tone != Tone::Fold;
        if top[0] == top[1] && end[0] == end[1] {
            p.rect(Rect::new(0., 0., w, h), ink.fill);
            if border && top[0] == 0. {
                p.rect(Rect::new(0., 0., w, 1.), ink.border);
            }
            if border && end[0] == h {
                p.rect(Rect::new(0., h - 1., w, 1.), ink.border);
            }
            continue;
        }
        // Sample at half-pixel intervals, clipping before submitting geometry
        // so even a deletion thousands of lines long has a small paint area.
        let steps = (w * 2.).ceil() as usize;
        let step = w / steps as f32;
        for i in 0..steps {
            let t = (i as f32 + 0.5) / steps as f32;
            let mix = t * t * (3. - 2. * t);
            let y = top[0] + mix * (top[1] - top[0]);
            let bottom = end[0] + mix * (end[1] - end[0]);
            let mut strip = |a: f32, b: f32, color| {
                let (from, to) = (a.max(0.), b.min(h));
                if to > from {
                    p.rect(Rect::new(i as f32 * step, from, step, to - from), color);
                }
            };
            strip(y, bottom, ink.fill);
            if border {
                strip(y, y + 1., ink.border);
                strip(bottom - 1., bottom, ink.border);
            }
        }
    }
}

pub fn overview(p: &mut Painter<'_>, patch: &Patch, split: bool, count: usize) {
    let (w, h) = p.size();
    p.rect(Rect::new(0., 0., w, h), p.theme().muted);
    let scale = (h / count as f32).min(CODE_HEIGHT);
    let mut next = 0.;
    for &i in &patch.split.changes {
        let b = &patch.split.blocks[i];
        let y = b.start(split) as f32 * scale;
        if y < next {
            continue;
        }
        let len = b.height(split);
        let color = Ink::new(p.theme(), Some(b.tone)).stripe;
        p.rect(
            Rect::new(
                1.,
                y.min((h - 2.).max(0.)),
                w - 2.,
                (len as f32 * scale).max(2.),
            ),
            color,
        );
        next = y + 1.;
    }
}
