//! Split scrolling and folding adapted from Winc v0.1.970, Copyright 2026
//! Chenyme and DEEIX AI, Apache-2.0. SourceNeo uses integer virtual rows
//! into a Git patch instead of a pair of editor buffers. See licenses/Winc-NOTICE.txt.
use super::{Kind, Line};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Insert,
    Remove,
    Modify,
    Fold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Code(usize),
    Fold(usize),
}

#[derive(Debug)]
pub struct Fold {
    pub lines: Range<usize>,
    pub first: usize,
    pub count: usize,
    pub open: bool,
}

impl Fold {
    pub fn from_context(lines: &[Line], only: Option<usize>) -> Vec<Self> {
        let mut folds = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            if lines[i].kind != Kind::Context {
                i += 1;
                continue;
            }
            let start = i;
            while i < lines.len() && lines[i].kind == Kind::Context {
                i += 1;
            }
            // Match the four lines of context requested in the compact Git patch.
            let change = |line: &Line| matches!(line.kind, Kind::Add | Kind::Delete);
            let head = if start > 0 && change(&lines[start - 1]) {
                4
            } else {
                0
            };
            let tail = if lines.get(i).is_some_and(change) {
                4
            } else {
                0
            };
            // --inter-hunk-context=1 joins single-line gaps *between* edits.
            // A lone line before the first hunk still has its own fold.
            let minimum = if head == 0 && tail != 0 { 1 } else { 2 };
            if i - start >= head + tail + minimum {
                let hidden = start + head..i - tail;
                let first = lines[hidden.start].new.unwrap();
                folds.push(Self {
                    count: hidden.len(),
                    lines: hidden,
                    first,
                    open: only.is_none_or(|n| n == first),
                });
            }
        }
        folds
    }
}

#[derive(Debug)]
pub struct Block {
    pub sides: [Range<usize>; 2],
    pub tone: Tone,
    pub position: usize,
    pub unified: usize,
}

impl Block {
    pub fn len(&self) -> usize {
        self.sides[0].len().max(self.sides[1].len())
    }

    pub fn height(&self, split: bool) -> usize {
        if split {
            self.len()
        } else {
            self.sides[0].len() + self.sides[1].len()
        }
    }

    pub fn start(&self, split: bool) -> usize {
        if split {
            self.position
        } else {
            self.unified
        }
    }
}

#[derive(Debug, Default)]
pub struct Split {
    pub rows: [Vec<Row>; 2],
    pub blocks: Vec<Block>,
    pub changes: Vec<usize>,
    pub len: usize,
}

impl Split {
    pub fn build(lines: &[Line], folds: &[Fold]) -> Self {
        let mut view = Self::default();
        let mut next = folds.iter().enumerate().peekable();
        let mut i = 0;
        while i < lines.len() {
            if let Some((id, fold)) = next.next_if(|(_, fold)| fold.lines.start == i) {
                let start = view.starts();
                view.both(Row::Fold(id));
                view.block(start, i, Tone::Fold);
                if !fold.open {
                    i = fold.lines.end;
                    continue;
                }
            }
            match lines[i].kind {
                Kind::Hunk => i += 1,
                Kind::Delete | Kind::Add => {
                    let start = view.starts();
                    let first = i;
                    for (side, kind) in [Kind::Delete, Kind::Add].into_iter().enumerate() {
                        let begin = i;
                        while i < lines.len() && lines[i].kind == kind {
                            i += 1;
                        }
                        if i > begin && lines.get(i).is_some_and(Line::newline_note) {
                            i += 1;
                        }
                        view.rows[side].extend((begin..i).map(Row::Code));
                    }
                    let tone = if start[0] == view.rows[0].len() {
                        Tone::Insert
                    } else if start[1] == view.rows[1].len() {
                        Tone::Remove
                    } else {
                        Tone::Modify
                    };
                    view.changes.push(view.blocks.len());
                    view.block(start, first, tone);
                }
                _ => {
                    view.both(Row::Code(i));
                    view.len += 1;
                    i += 1;
                }
            }
        }
        view
    }

    fn starts(&self) -> [usize; 2] {
        [self.rows[0].len(), self.rows[1].len()]
    }

    fn both(&mut self, row: Row) {
        for column in &mut self.rows {
            column.push(row);
        }
    }

    fn block(&mut self, start: [usize; 2], unified: usize, tone: Tone) {
        let block = Block {
            sides: [start[0]..self.rows[0].len(), start[1]..self.rows[1].len()],
            tone,
            position: self.len,
            unified,
        };
        self.len += block.len();
        self.blocks.push(block);
    }

    pub fn change(&self, i: usize) -> &Block {
        &self.blocks[self.changes[i]]
    }

    pub fn nearest_change(&self, pos: usize, split: bool) -> usize {
        let next = self
            .changes
            .partition_point(|&i| self.blocks[i].start(split) <= pos);
        if next == 0 || next == self.changes.len() {
            return next.saturating_sub(1);
        }
        let current = self.change(next - 1);
        let end = current.start(split) + current.height(split);
        if self.change(next).start(split) - pos < pos.saturating_sub(end) {
            next
        } else {
            next - 1
        }
    }

    // Unchanged text scrolls 1:1. Inside a change the shorter side advances
    // in proportion to its length, including zero for a pure insertion.
    pub fn rows_at(&self, pos: usize) -> [usize; 2] {
        let next = self.blocks.partition_point(|b| b.position + b.len() <= pos);
        let Some(b) = self.blocks.get(next) else {
            return self
                .starts()
                .map(|end| end.saturating_sub(self.len.saturating_sub(pos)));
        };
        [0, 1].map(|side| {
            let span = &b.sides[side];
            if pos < b.position {
                span.start - (b.position - pos)
            } else {
                span.start + ((pos - b.position) * span.len() + b.len() / 2) / b.len()
            }
        })
    }

    pub fn tops(&self, top: usize, visible: usize) -> [usize; 2] {
        let anchor = top.min(visible / 2);
        self.rows_at(top + anchor)
            .map(|row| row.saturating_sub(anchor))
    }

    pub fn position_of(&self, side: usize, row: usize) -> usize {
        let next = self.blocks.partition_point(|b| b.sides[side].end <= row);
        let Some(b) = self.blocks.get(next) else {
            return self.len - self.rows[side].len().saturating_sub(row);
        };
        let span = &b.sides[side];
        if row < span.start {
            b.position - (span.start - row)
        } else {
            b.position + (row - span.start) * b.len() / span.len()
        }
    }
}
