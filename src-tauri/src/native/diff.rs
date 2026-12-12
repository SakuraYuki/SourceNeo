//! Parse Git's unified patch once, on the worker. Both layouts refer to the
//! same lines, so toggling the view never calls Git or redoes the word diff.
mod split;
use similar::{ChangeTag, TextDiff};
pub use split::{Block, Fold, Row, Split, Tone};
use std::ops::Range;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Context,
    Add,
    Delete,
    Hunk,
    Note,
    Plain,
}

#[derive(Debug)]
pub struct Line {
    pub kind: Kind,
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub text: String,
    pub marks: Vec<Range<usize>>,
}

impl Line {
    // Git localizes the text after the backslash. The marker belongs to
    // the preceding line, even when it separates the two halves of an edit.
    fn newline_note(&self) -> bool {
        self.kind == Kind::Note && self.text.starts_with("\\ ")
    }
}

#[derive(Default, Debug)]
pub struct Patch {
    pub raw: String,
    pub lines: Vec<Line>,
    pub split: Split,
    pub folds: Vec<Fold>,
    pub limited: bool,
    pub largest_number: usize,
    pub added: usize,
    pub clipped: bool,
    pub removed: usize,
}

fn hunk(line: &str) -> Option<(usize, usize)> {
    let mut fields = line.strip_prefix("@@ ")?.split_whitespace();
    let old = fields
        .next()?
        .strip_prefix('-')?
        .split(',')
        .next()?
        .parse()
        .ok()?;
    let new = fields
        .next()?
        .strip_prefix('+')?
        .split(',')
        .next()?
        .parse()
        .ok()?;
    (fields.next()? == "@@").then_some((old, new))
}

impl Patch {
    pub fn line_index(&self, row: usize, side: usize, split: bool) -> Option<usize> {
        if split {
            match self.split.rows[side].get(row)? {
                Row::Code(index) => Some(*index),
                Row::Fold(_) => None,
            }
        } else {
            (row < self.lines.len()).then_some(row)
        }
    }

    pub fn parse(raw: String, plain: bool) -> Self {
        let mut result = Self::default();
        let mut numbers: Option<(usize, usize)> = None;
        let mut header = false;
        // A patch can contain millions of empty lines even below the process
        // byte limit. Keep the original for copying, bound the display model.
        for (i, line) in raw.lines().enumerate() {
            let truncated = i == 100_000;
            let (kind, old, new, text) = if truncated {
                (
                    Kind::Note,
                    None,
                    None,
                    "预览到此为止，复制补丁可取得完整内容（预览上限 10 万行）",
                )
            } else if plain {
                (Kind::Plain, None, Some(i + 1), line)
            } else if line.starts_with("diff --git ") {
                header = true;
                numbers = None;
                continue;
            } else if let Some((a, b)) = hunk(line) {
                header = false;
                let first = numbers.map_or(1, |(_, next)| next);
                if b > first {
                    let index = result.lines.len();
                    result.folds.push(Fold {
                        lines: index..index + 1,
                        first,
                        count: b - first,
                        open: false,
                    });
                }
                numbers = Some((a, b));
                (Kind::Hunk, None, None, line)
            } else if header
                && (line.starts_with("index ")
                    || line.starts_with("--- ")
                    || line.starts_with("+++ "))
            {
                continue;
            } else if let Some((a, b)) = &mut numbers {
                let current = (Some(*a), Some(*b));
                match line.as_bytes().first() {
                    Some(b'-') => {
                        *a += 1;
                        result.removed += 1;
                        (Kind::Delete, current.0, None, &line[1..])
                    }
                    Some(b'+') => {
                        *b += 1;
                        result.added += 1;
                        (Kind::Add, None, current.1, &line[1..])
                    }
                    Some(b' ') | None => {
                        *a += 1;
                        *b += 1;
                        (
                            Kind::Context,
                            current.0,
                            current.1,
                            line.strip_prefix(' ').unwrap_or(line),
                        )
                    }
                    _ => (Kind::Note, None, None, line),
                }
            } else {
                (Kind::Note, None, None, line)
            };
            // Minified assets can be a single multi-megabyte line. Bound the
            // text shaped on the UI thread, but keep the patch intact for copy.
            let text = if text.len() > 8192 {
                result.clipped = true;
                format!("{}…", super::prefix(text, 8192))
            } else {
                text.to_owned()
            };
            result.largest_number = result.largest_number.max(old.max(new).unwrap_or(0));
            result.lines.push(Line {
                kind,
                old,
                new,
                text,
                marks: Vec::new(),
            });
            if truncated {
                result.limited = true;
                break;
            }
        }
        result.highlight();
        result.reflow();
        result.raw = raw;
        result
    }

    pub fn reflow(&mut self) {
        self.split = Split::build(&self.lines, &self.folds);
    }

    pub fn load_context(&mut self, only: Option<usize>) {
        self.folds = Fold::from_context(&self.lines, only);
        self.reflow();
    }

    pub fn row_index(&self, row: Row) -> usize {
        match row {
            Row::Code(i) => i,
            Row::Fold(id) => self.folds[id].lines.start,
        }
    }

    pub fn split_position(&self, index: usize) -> usize {
        // A header can precede a pure deletion. Its right column may not
        // have a line until after the entire block.
        let side = match self.lines[index].kind {
            Kind::Delete => 0,
            Kind::Note
                if self.lines[index].newline_note()
                    && index > 0
                    && self.lines[index - 1].kind == Kind::Delete =>
            {
                0
            }
            Kind::Hunk
                if self
                    .lines
                    .get(index + 1)
                    .is_some_and(|l| l.kind == Kind::Delete) =>
            {
                0
            }
            _ => 1,
        };
        let rows = &self.split.rows[side];
        let mut row = rows.partition_point(|&row| self.row_index(row) < index);
        if let Some(Row::Fold(id)) = row.checked_sub(1).and_then(|i| rows.get(i)) {
            if !self.folds[*id].open && self.folds[*id].lines.contains(&index) {
                row -= 1;
            }
        }
        self.split.position_of(side, row)
    }

    pub fn unified_position(&self, pos: usize) -> usize {
        let [left, right] = self.split.rows_at(pos);
        let i = self
            .split
            .blocks
            .partition_point(|b| b.position + b.len() <= pos);
        let right_longer = self
            .split
            .blocks
            .get(i)
            .is_some_and(|b| b.position <= pos && b.sides[1].len() > b.sides[0].len());
        let a = self.split.rows[0].get(left);
        let b = self.split.rows[1].get(right);
        let row = if right_longer { b.or(a) } else { a.or(b) };
        row.map_or(0, |&r| self.row_index(r))
    }

    fn highlight(&mut self) {
        let deadline = Instant::now() + Duration::from_millis(40);
        let mut row = 0;
        while row < self.lines.len() {
            let kind = self.lines[row].kind;
            if !matches!(kind, Kind::Add | Kind::Delete) {
                row += 1;
                continue;
            }
            let mut old = row;
            while row < self.lines.len() && self.lines[row].kind == Kind::Delete {
                row += 1;
            }
            let split = row;
            if self.lines.get(row).is_some_and(Line::newline_note) {
                row += 1;
            }
            let mut new = row;
            while row < self.lines.len() && self.lines[row].kind == Kind::Add {
                row += 1;
            }
            // A newly inserted comment should not be paired with the old
            // statement below it. Look ahead on the longer side only.
            while old < split && new < row {
                let left = split - old;
                let right = row - new;
                if left != right && Instant::now() < deadline {
                    let (longer, shorter) = if left > right { (old, new) } else { (new, old) };
                    let extra = left.abs_diff(right).min(8);
                    let skip = matching_line(
                        &self.lines[shorter],
                        &self.lines[longer..=longer + extra],
                        deadline,
                    );
                    if left > right {
                        old += skip;
                    } else {
                        new += skip;
                    }
                }
                if Instant::now() < deadline {
                    let (before, after) = self.lines.split_at_mut(new);
                    mark_words(&mut before[old], &mut after[0], deadline);
                }
                old += 1;
                new += 1;
            }
        }
    }
}

fn matching_line(line: &Line, choices: &[Line], deadline: Instant) -> usize {
    let mut best = 0;
    let mut score = 0.4;
    for (i, other) in choices.iter().enumerate() {
        if Instant::now() >= deadline {
            break;
        }
        if line.text.len() + other.text.len() > 4096 {
            continue;
        }
        let similarity = TextDiff::configure()
            .deadline(deadline)
            .diff_unicode_words(line.text.trim(), other.text.trim())
            .ratio();
        if similarity > score {
            best = i;
            score = similarity;
        }
    }
    best
}

fn mark_words(old: &mut Line, new: &mut Line, deadline: Instant) {
    if old.text.len() + new.text.len() > 4096 {
        return;
    }
    let diff = TextDiff::configure()
        .deadline(deadline)
        .diff_unicode_words(&old.text, &new.text);
    let (mut a, mut b) = (0, 0);
    for change in diff.iter_all_changes() {
        let n = change.value().len();
        match change.tag() {
            ChangeTag::Delete => {
                extend(&mut old.marks, a, n);
                a += n;
            }
            ChangeTag::Insert => {
                extend(&mut new.marks, b, n);
                b += n;
            }
            ChangeTag::Equal => {
                a += n;
                b += n;
            }
        }
    }
}

fn extend(ranges: &mut Vec<Range<usize>>, start: usize, n: usize) {
    if let Some(last) = ranges.last_mut().filter(|r| r.end == start) {
        last.end += n;
    } else {
        ranges.push(start..start + n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligns_changes_and_tracks_separate_line_numbers() {
        let patch = Patch::parse("diff --git a/a b/a\nindex 1..2\n--- a/a\n+++ b/a\n@@ -9,3 +9,2 @@ fn run\n keep\n-let foo = 12;\n-delete\n+let foo = 98;\n@@ -80 +79 @@\n--- code\n+++ code\n\\ No newline at end of file".into(), false);
        assert_eq!(patch.split.changes.len(), 2);
        assert_eq!(patch.split.change(0).sides, [2..4, 2..3]);
        assert_eq!(patch.split.change(1).sides, [5..6, 4..6]);
        assert_eq!(patch.split.rows[1][5], Row::Code(8));
        assert_eq!(patch.split.rows[0].last(), Some(&Row::Code(6)));
        assert_eq!(patch.split.rows[1][3], Row::Fold(1));
        assert_eq!(patch.folds[1].count, 68);
        assert_eq!(patch.lines[2].marks, vec![10..12]);
        assert_eq!(patch.lines[4].new, Some(10));
        assert_eq!(patch.lines[6].old, Some(80));
        assert_eq!(patch.lines[7].text, "++ code");
        assert_eq!((patch.added, patch.removed), (2, 3));
        assert_eq!(patch.lines.last().unwrap().kind, Kind::Note);
    }

    #[test]
    fn keeps_missing_newline_notes_on_their_own_side_of_one_edit() {
        for new_note in ["", "\n\\ No newline at end of file"] {
            let raw = format!(
                "@@ -1 +1 @@\n-let n = 10;\n\\ No newline at end of file\n+let n = 20;{new_note}"
            );
            let patch = Patch::parse(raw.clone(), false);
            assert_eq!(patch.split.changes.len(), 1);
            assert_eq!(patch.split.change(0).tone, Tone::Modify);
            assert_eq!(patch.split.rows[0], [Row::Code(1), Row::Code(2)]);
            assert_eq!(patch.split.rows[1][0], Row::Code(3));
            assert_eq!(
                patch.split.rows[1].len(),
                1 + usize::from(!new_note.is_empty())
            );
            assert_eq!(patch.split_position(2), 1);
            for (line, word) in [(&patch.lines[1], "10"), (&patch.lines[3], "20")] {
                assert_eq!(line.marks.len(), 1);
                assert_eq!(&line.text[line.marks[0].clone()], word);
            }
            assert_eq!(patch.raw, raw);
        }
    }

    #[test]
    fn scrolls_through_long_one_sided_edits_and_rejoins_the_context() {
        let raw = format!(
            "@@ -1,122 +1,82 @@\n{} middle\n{} end",
            "-old\n".repeat(120),
            "+new\n".repeat(80)
        );
        let patch = Patch::parse(raw, false);
        let view = &patch.split;
        assert_eq!(view.len, 202);
        assert_eq!(view.tops(0, 20), [0, 0]);
        assert_eq!(view.tops(60, 20), [60, 0]);
        assert_eq!(view.tops(150, 20), [111, 150 - 120]);
        assert_eq!(view.rows_at(201), [121, 81]);
        assert_eq!(view.nearest_change(160, true), 1);
        for pos in 0..view.len {
            let raw = patch.unified_position(pos);
            assert_eq!(patch.split_position(raw), pos);
        }
        let removed = Patch::parse("@@ -1,2 +0,0 @@\n-a\n-b".into(), false);
        assert_eq!(removed.split_position(0), 0);
        assert!(removed.split.rows[1].is_empty());
    }

    #[test]
    fn untracked_source_is_never_parsed_as_a_patch() {
        let patch = Patch::parse("@@ -1 +1 @@\n+literal\n-text".into(), true);
        assert!(patch.split.changes.is_empty());
        assert_eq!(patch.lines[1].text, "+literal");
        assert_eq!(patch.lines[2].new, Some(3));
    }

    #[test]
    fn keeps_tabs_and_the_original_patch_when_limiting_a_long_line() {
        let raw = format!("@@ -1 +1 @@\n-\tlet foo = 1;\n+\t{}", "中文".repeat(10000));
        let patch = Patch::parse(raw.clone(), false);
        assert!(patch.clipped);
        assert_eq!(patch.raw, raw);
        assert_eq!(patch.lines[1].text, "\tlet foo = 1;");
        assert!(patch.lines[2].text.len() <= 8195);
        assert!(patch.lines[2].text.ends_with('…'));
    }

    #[test]
    fn highlights_matched_words_without_inserting_alignment_rows() {
        let add = Patch::parse(
            "@@ -1 +1,2 @@\n-let retries = 1;\n+// retry transient failures\n+let retries = 3;"
                .into(),
            false,
        );
        assert_eq!(add.split.rows[0], [Row::Code(1)]);
        assert_eq!(add.split.rows[1], [Row::Code(2), Row::Code(3)]);
        assert_eq!(add.lines[3].marks, vec![14..15]);
        let del = Patch::parse(
            "@@ -1,2 +1 @@\n-# removed comment\n-call(old_value)\n+call(new_value)".into(),
            false,
        );
        assert_eq!(del.split.rows[1], [Row::Code(3)]);
        assert!(!del.lines[2].marks.is_empty());
    }

    #[test]
    fn handles_renames_binary_and_non_ascii_words() {
        let meta = Patch::parse(
            "diff --git a/a b/b\nrename from a\nrename to b\nBinary files a/a and b/b differ"
                .into(),
            false,
        );
        assert_eq!(meta.lines.len(), 3);
        let patch = Patch::parse("@@ -1 +1 @@\n-颜色 blue 🪴\n+颜色 green 🪴".into(), false);
        let line = &patch.lines[2];
        assert_eq!(&line.text[line.marks[0].clone()], "green");
    }
}
