//! Parse Git's unified patch once, on the worker. Both layouts refer to the
//! same lines, so toggling the view never calls Git or redoes the word diff.
use similar::{ChangeTag, TextDiff};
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

#[derive(Default, Debug)]
pub struct Patch {
    pub raw: String,
    pub lines: Vec<Line>,
    pub pairs: Vec<[Option<usize>; 2]>,
    pub hunks: Vec<[usize; 2]>,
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
            self.pairs[row][side]
        } else {
            Some(row)
        }
    }

    pub fn parse(raw: String, plain: bool) -> Self {
        let mut result = Self::default();
        let mut numbers = None;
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
            result.lines.push(Line {
                kind,
                old,
                new,
                text,
                marks: Vec::new(),
            });
            if truncated {
                break;
            }
        }
        result.align();
        result.raw = raw;
        result
    }

    fn align(&mut self) {
        let deadline = Instant::now() + Duration::from_millis(40);
        let mut row = 0;
        while row < self.lines.len() {
            let kind = self.lines[row].kind;
            if !matches!(kind, Kind::Add | Kind::Delete) {
                if kind == Kind::Hunk {
                    self.hunks.push([row, self.pairs.len()]);
                }
                self.pairs.push([Some(row), Some(row)]);
                row += 1;
                continue;
            }
            let mut old = row;
            while row < self.lines.len() && self.lines[row].kind == Kind::Delete {
                row += 1;
            }
            let split = row;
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
                    for _ in 0..skip {
                        if left > right {
                            self.pairs.push([Some(old), None]);
                            old += 1;
                        } else {
                            self.pairs.push([None, Some(new)]);
                            new += 1;
                        }
                    }
                }
                self.pairs.push([Some(old), Some(new)]);
                if Instant::now() < deadline {
                    let (before, after) = self.lines.split_at_mut(new);
                    mark_words(&mut before[old], &mut after[0], deadline);
                }
                old += 1;
                new += 1;
            }
            self.pairs.extend((old..split).map(|i| [Some(i), None]));
            self.pairs.extend((new..row).map(|i| [None, Some(i)]));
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
        assert_eq!(patch.hunks, [[0, 0], [5, 4]]);
        assert_eq!(patch.pairs[2], [Some(2), Some(4)]);
        assert_eq!(patch.pairs[3], [Some(3), None]);
        assert_eq!(patch.lines[2].marks, vec![10..12]);
        assert_eq!(patch.lines[4].new, Some(10));
        assert_eq!(patch.lines[6].old, Some(80));
        assert_eq!(patch.lines[7].text, "++ code");
        assert_eq!((patch.added, patch.removed), (2, 3));
        assert_eq!(patch.lines.last().unwrap().kind, Kind::Note);
    }

    #[test]
    fn untracked_source_is_never_parsed_as_a_patch() {
        let patch = Patch::parse("@@ -1 +1 @@\n+literal\n-text".into(), true);
        assert!(patch.hunks.is_empty());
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
    fn inserts_a_gap_before_the_matching_statement_on_either_side() {
        let add = Patch::parse(
            "@@ -1 +1,2 @@\n-let retries = 1;\n+// retry transient failures\n+let retries = 3;"
                .into(),
            false,
        );
        assert_eq!(add.pairs[1..], [[None, Some(2)], [Some(1), Some(3)]]);
        assert_eq!(add.lines[3].marks, vec![14..15]);
        let del = Patch::parse(
            "@@ -1,2 +1 @@\n-# removed comment\n-call(old_value)\n+call(new_value)".into(),
            false,
        );
        assert_eq!(del.pairs[1..], [[Some(1), None], [Some(2), Some(3)]]);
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
