use super::*;
use diff::{Block, Kind, Line, Patch, Row, Tone};

#[derive(Clone, Copy)]
enum Load {
    Compact,
    All,
    Gap(usize),
}

#[derive(Clone)]
pub enum Source {
    Commit(Commit),
    Working,
    Stash(StashEntry),
    Compare { head: String, target: String },
}

impl Source {
    pub fn hash(&self) -> Option<&str> {
        match self {
            Self::Commit(c) => Some(&c.hash),
            Self::Stash(s) => Some(&s.hash),
            _ => None,
        }
    }

    fn title(&self) -> String {
        match self {
            Self::Commit(c) => format!(
                "{}   {}{}",
                short(&c.hash),
                c.subject,
                if c.parents.len() > 1 {
                    "  ·  与第一父提交比较"
                } else {
                    ""
                }
            ),
            Self::Working => "工作区改动".into(),
            Self::Stash(s) => format!("{}   {}", s.reference, s.message),
            Self::Compare { head, target } => {
                format!("上游 {}  →  本地 {}", short(target), short(head))
            }
        }
    }
}

pub struct Viewer {
    pub source: Source,
    pub full: bool,
    id: u64,
    request: Arc<()>,
    files: Vec<ChangedFile>,
    index: usize,
    side: &'static str,
    expanded: bool,
    loading: bool,
    error: Option<String>,
    patch: Patch,
    scroll: CodeScroll,
    hide_files: bool,
    focus_file: Option<usize>,
}

#[derive(Default)]
struct CodeScroll {
    split: bool,
    top: Option<usize>,
    left: f32,
    max: f32,
    jump: Option<usize>,
    hunk: usize,
    highlight: bool,
    select: Option<Selection>,
    dragging: bool,
    width: f32,
    visible: usize,
}

impl CodeScroll {
    // Keep the first visible source line in place when the hidden text is
    // fetched or a section is closed. A collapsed gap anchors to its first line.
    fn anchor(&self, patch: &Patch) -> Option<(usize, usize)> {
        let top = self.top?;
        let index = if self.split {
            patch.unified_position(top)
        } else {
            top
        };
        if let Some(fold) = patch.folds.iter().find(|f| f.lines.start == index) {
            return Some((1, fold.first));
        }
        let line = patch.lines.get(index)?;
        line.new
            .map(|n| (1, n))
            .or_else(|| line.old.map(|n| (0, n)))
    }

    fn restore(&mut self, patch: &Patch, anchor: Option<(usize, usize)>) {
        self.select = None;
        self.dragging = false;
        self.max = 0.;
        self.top = None;
        self.highlight = false;
        self.hunk = self.hunk.min(patch.split.changes.len().saturating_sub(1));
        self.jump = anchor.and_then(|(side, n)| {
            let index = patch
                .lines
                .iter()
                .position(|line| [line.old, line.new][side] == Some(n))
                .or_else(|| {
                    patch
                        .folds
                        .iter()
                        .find(|f| (f.first..f.first + f.count).contains(&n))
                        .map(|f| f.lines.start)
                })
                // Git omits the tail after the last compact hunk. When
                // collapsing there, stay by the last change, not at the top.
                .or_else(|| patch.lines.len().checked_sub(1))?;
            Some(if self.split {
                patch.split_position(index)
            } else {
                index
            })
        });
    }
    fn layout(&mut self, patch: &Patch, split: bool) {
        if self.split == split {
            return;
        }
        // Layouts share line indices. Map the first visible line only when
        // switching views, including a switch through the Settings dialog.
        if let Some(row) = self.top.take() {
            self.jump = Some(if split {
                patch.split_position(row)
            } else {
                patch.unified_position(row)
            });
        }
        self.split = split;
        self.dragging = false;
        self.select = None;
        self.max = 0.;
    }
}

#[derive(Clone, Copy)]
struct Selection {
    side: usize,
    start: (usize, usize),
    end: (usize, usize),
}

impl Selection {
    fn text(&self, patch: &Patch, split: bool) -> String {
        (self.start.0.min(self.end.0)..=self.start.0.max(self.end.0))
            .filter_map(|row| {
                let line = &patch.lines[patch.line_index(row, self.side, split)?];
                let range = self.range(self.side, row, line, split)?;
                line.text.get(range)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn range(
        &self,
        side: usize,
        row: usize,
        line: &Line,
        split: bool,
    ) -> Option<std::ops::Range<usize>> {
        let (start, end) = (self.start.min(self.end), self.start.max(self.end));
        if side != self.side || row < start.0 || row > end.0 || start == end {
            return None;
        }
        // Shared patch metadata isn't source text from either column.
        if split && start.0 != end.0 && matches!(line.kind, Kind::Hunk | Kind::Note) {
            return None;
        }
        let from = if row == start.0 { start.1 } else { 0 };
        let to = if row == end.0 { end.1 } else { line.text.len() };
        Some(from..to)
    }
}

fn sides(status: &str) -> Vec<(&'static str, &'static str)> {
    if status == "??" {
        return vec![("untracked", "未跟踪")];
    }
    if status.contains('U') || matches!(status, "AA" | "DD") {
        return vec![("unstaged", "冲突")];
    }
    let mut values = vec![];
    if !status.starts_with(' ') {
        values.push(("staged", "已暂存"));
    }
    if !status.ends_with(' ') {
        values.push(("unstaged", "未暂存"));
    }
    values
}

impl Desktop {
    pub fn inspect(&mut self, source: Source) {
        let id = self.serial();
        let path = self.selected.clone();
        self.viewer = Some(Viewer {
            id,
            request: Arc::default(),
            full: false,
            source: source.clone(),
            files: vec![],
            index: 0,
            side: "",
            expanded: false,
            loading: true,
            error: None,
            patch: Patch::default(),
            scroll: CodeScroll::default(),
            hide_files: false,
            focus_file: None,
        });
        if matches!(source, Source::Compare { .. }) {
            let files = self
                .lists
                .comparison
                .as_ref()
                .map(|c| c.files.clone())
                .unwrap_or_default();
            self.got_files(Ok(files));
            return;
        }
        self.jobs.read_latest(
            &mut self.viewer.as_mut().unwrap().request,
            move |s| match source {
                Source::Commit(c) => s.commit_changes(&path, &c.hash).map(|v| v.files),
                Source::Working => s.working_changes(&path),
                Source::Stash(entry) => {
                    s.stash_changes_at(&path, &entry.reference, Some(&entry.hash))
                }
                Source::Compare { .. } => unreachable!(),
            },
            |app, r| app.got_files(r),
        );
    }

    fn got_files(&mut self, result: Result<Vec<ChangedFile>>) {
        let Some(v) = self.viewer.as_mut() else {
            return;
        };
        v.loading = false;
        match result {
            Ok(files) => {
                v.files = files;
                if !v.files.is_empty() {
                    self.show_file(0, None, Load::Compact);
                }
            }
            Err(e) => v.error = Some(e.message),
        }
    }

    fn show_file(&mut self, index: usize, side: Option<&'static str>, load: Load) {
        let id = self.serial();
        let Some(v) = self.viewer.as_mut() else {
            return;
        };
        let file = &v.files[index];
        let path = self.selected.clone();
        let source = v.source.clone();
        let name = file.path.clone();
        let side = side.unwrap_or_else(|| {
            if matches!(source, Source::Working) {
                sides(&file.status)[0].0
            } else {
                ""
            }
        });
        let expanded = !matches!(load, Load::Compact);
        let preserve = v.index == index && v.side == side && !v.patch.lines.is_empty();
        if !preserve {
            v.id = id;
            v.patch = Patch::default();
            v.expanded = false;
            v.scroll = CodeScroll::default();
        }
        v.index = index;
        v.loading = true;
        v.error = None;
        v.side = side;
        self.jobs.read_latest(
            &mut v.request,
            move |s| {
                let text = match source {
                    Source::Commit(c) => s.commit_diff(&path, &c.hash, &name, expanded)?,
                    Source::Stash(e) => {
                        s.stash_patch_at(&path, &e.reference, &name, Some(&e.hash), expanded)?
                    }
                    Source::Working => s.working_patch(&path, &name, side, expanded)?,
                    Source::Compare { head, target } => {
                        s.compare_patch(&path, &head, &target, &name, expanded)?
                    }
                };
                let mut patch = Patch::parse(text, side == "untracked");
                if expanded {
                    if patch.limited
                        || patch
                            .raw
                            .ends_with("\n[预览已截断：最多 256 KiB / 2,000 行]")
                    {
                        return Err(GitError::new(
                            "preview",
                            "展开后超出预览上限，已保留原来的差异。",
                        ));
                    }
                    patch.load_context(match load {
                        Load::Gap(first) => Some(first),
                        _ => None,
                    });
                }
                Ok(patch)
            },
            move |app, r| {
                let Some(viewer) = app.viewer.as_mut() else {
                    return;
                };
                viewer.loading = false;
                match r {
                    Ok(patch) => {
                        viewer.expanded = expanded;
                        if preserve {
                            let anchor = viewer.scroll.anchor(&viewer.patch);
                            viewer.scroll.restore(&patch, anchor);
                        }
                        viewer.patch = patch;
                        viewer.id = id;
                    }
                    Err(e) if preserve => app.error(e),
                    Err(e) => viewer.error = Some(e.message),
                }
            },
        );
    }

    pub fn viewer_ui(&mut self, ui: &mut Ui<'_>) {
        let Some(v) = &mut self.viewer else {
            return;
        };
        let t = ui.theme();
        let width = ui.available_width();
        let working = matches!(v.source, Source::Working);
        // Let the active popover or context menu consume Escape first.
        let mut close = !working && ui.key_pressed(Key::Escape);
        let mut next = None;
        let mut retry = false;
        let narrow = width < 640.;
        ui.row()
            .w_fill()
            .h(32)
            .px(8)
            .gap(4)
            .bg(t.muted)
            .children(|ui| {
                if icon(
                    ui,
                    if v.hide_files {
                        IconName::SidebarCollapsed
                    } else {
                        IconName::Sidebar
                    },
                    "显示或隐藏文件列表",
                ) {
                    v.hide_files = !v.hide_files;
                }
                let title = v.source.title();
                let heading = truncated(
                    ui,
                    &title,
                    Font::ui(12.).weight(cpui::FontWeight::SEMIBOLD),
                    t.foreground,
                );
                if let Source::Commit(c) = &v.source {
                    if heading.hovered() {
                        ui.set_cursor(cpui::CursorIcon::Pointer);
                    }
                    ui.popover(&heading)
                        .w(width.min(430.) - 16.)
                        .children(|ui| {
                            ui.text(&c.subject).font_semibold().w_fill().selectable();
                            ui.text(format_args!("{} · {}", c.author, time(&c.date)))
                                .muted()
                                .selectable();
                            ui.text(&c.hash).mono().w_fill().selectable();
                            if !c.parents.is_empty() {
                                ui.separator();
                                ui.text("父提交").muted();
                                for parent in &c.parents {
                                    ui.text(parent).mono().w_fill().selectable();
                                }
                            }
                        });
                }
                if let Some(hash) = v.source.hash() {
                    if icon(ui, IconName::Copy, "复制提交 SHA") {
                        ui.copy_text(hash);
                    }
                }
                if !narrow {
                    ui.text(format_args!("{} 个文件", v.files.len()))
                        .text_size(12)
                        .muted();
                }
                if !working {
                    if icon(
                        ui,
                        if v.full {
                            IconName::Shrink
                        } else {
                            IconName::Expand
                        },
                        "展开或还原差异视图",
                    ) {
                        v.full = !v.full;
                    }
                    close |= icon(ui, IconName::Close, "关闭差异");
                } else {
                    retry = icon(ui, IconName::Refresh, "刷新文件列表");
                }
            });
        if v.files.is_empty() {
            if v.loading {
                waiting(ui, "正在读取变更文件…");
            } else if let Some(e) = &v.error {
                ui.column().fill().center().p(12).gap(10).children(|ui| {
                    ui.text(e).text_color(t.danger).selectable();
                    retry |= ui.button("重试").clicked();
                });
            } else {
                empty(
                    ui,
                    IconName::Check,
                    if working {
                        "工作区干净"
                    } else {
                        "没有文件变更"
                    },
                );
            }
        } else {
            let compact = narrow && !v.hide_files && v.files.len() > 1;
            if compact {
                let items: Vec<_> = v
                    .files
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (i, &f.path))
                    .collect();
                let mut chosen = v.index;
                if ui.select(&mut chosen, &items).small().w_fill().changed() {
                    next = Some((chosen, None, Load::Compact));
                }
            }
            let mut render = |ui: &mut Ui<'_>, v: &mut Viewer| v.code(ui, &mut self.prefs.split);
            if compact || v.hide_files || v.files.len() == 1 {
                if let Some(action) = render(ui, v) {
                    next = Some(action);
                }
            } else {
                let mut size = self.prefs.files_width;
                ui.resizable(&mut size)
                    .min(140)
                    .max(380)
                    .min_rest(425)
                    .first(|ui| {
                        let mut clicked = None;
                        ui.column().fill().bg(t.muted).children(|ui| {
                            let list = ui.list(v.files.len()).fill().row_height(FILE_HEIGHT).show(
                                |ui, i| {
                                    let file = &v.files[i];
                                    let base = if i == v.index {
                                        t.muted.mix(t.accent, 0.13)
                                    } else {
                                        t.muted
                                    };
                                    let color = match file.status.trim().chars().next() {
                                        Some('A' | '?') => t.success,
                                        Some('D' | 'U') => t.danger,
                                        Some('M') => t.warning,
                                        _ => t.accent,
                                    };
                                    let mut clipped = false;
                                    let row = ui
                                        .canvas(Sizing::FILL, FILE_HEIGHT)
                                        .focusable()
                                        .keys(&[Key::Enter, Key::Up, Key::Down])
                                        .aria_label(&file.path)
                                        .aria_description(file.status.trim())
                                        .paint(|p| {
                                            let (w, h) = p.size();
                                            let bg = if p.response().hovered() {
                                                base.mix(t.accent, 0.07)
                                            } else {
                                                base
                                            };
                                            p.rect(Rect::new(0., 0., w, h), bg);
                                            if i == v.index {
                                                p.rect(Rect::new(0., 0., 2., h), t.accent);
                                            }
                                            p.text(
                                                Font::mono(11.),
                                                (8., 7.5),
                                                file.status.trim(),
                                                color,
                                            );
                                            let font = Font::ui(12.);
                                            let (dir, name) = file
                                                .path
                                                .rsplit_once('/')
                                                .unwrap_or(("", file.path.as_str()));
                                            let title = fit(p, font, name, w - 36.);
                                            clipped = title != name;
                                            let end = 36. + p.measure(font, &title);
                                            p.text(font, (28., 6.5), title, t.foreground);
                                            if !dir.is_empty() && w - end > 30. {
                                                let small = Font::ui(11.);
                                                let path = fit(p, small, dir, w - end - 6.);
                                                clipped |= path != dir;
                                                p.text(small, (end, 7.5), path, t.muted_foreground);
                                            } else {
                                                clipped |= !dir.is_empty();
                                            }
                                        });
                                    if v.focus_file == Some(i) {
                                        ui.focus(&row);
                                        v.focus_file = None;
                                    }
                                    if ui.key_pressed_on(&row, Key::Up) {
                                        clicked = Some(i.saturating_sub(1));
                                    } else if ui.key_pressed_on(&row, Key::Down) {
                                        clicked = Some((i + 1).min(v.files.len() - 1));
                                    }
                                    if row.hovered() && clipped {
                                        ui.tooltip(
                                            &row,
                                            match &file.old_path {
                                                Some(old) => format!("{old} → {}", file.path),
                                                None => file.path.clone(),
                                            },
                                        );
                                    }
                                    if row.clicked() || ui.key_pressed_on(&row, Key::Enter) {
                                        clicked = Some(i);
                                    }
                                },
                            );
                            if let Some(i) = clicked {
                                ui.scroll_to_row(&list, i);
                                v.focus_file = Some(i);
                            }
                        });
                        if let Some(i) = clicked.filter(|i| *i != v.index) {
                            next = Some((i, None, Load::Compact));
                        }
                    })
                    .second(|ui| {
                        if let Some(action) = render(ui, v) {
                            next = Some(action);
                        }
                    });
                self.prefs.files_width = size;
            }
        }
        if close {
            self.viewer = None;
        } else if retry {
            let source = v.source.clone();
            self.inspect(source);
        } else if let Some((i, side, load)) = next {
            self.show_file(i, side, load);
        }
    }
}

const FILE_HEIGHT: f32 = 30.;
const CODE_HEIGHT: f32 = 19.2;
const FONT: Font = Font::mono(12.);

impl Viewer {
    fn fold(&mut self, id: Option<usize>) {
        let anchor = self.scroll.anchor(&self.patch);
        if let Some(id) = id {
            let fold = &mut self.patch.folds[id];
            fold.open = !fold.open;
        } else {
            for fold in &mut self.patch.folds {
                fold.open = true;
            }
        }
        self.patch.reflow();
        self.scroll.restore(&self.patch, anchor);
    }

    fn code(
        &mut self,
        ui: &mut Ui<'_>,
        split: &mut bool,
    ) -> Option<(usize, Option<&'static str>, Load)> {
        let width = ui.available_width();
        let t = ui.theme();
        let plain = self.side == "untracked";
        let copy_label = match self.source {
            Source::Working | Source::Stash(_) => "复制预览",
            Source::Commit(_) | Source::Compare { .. } => "复制补丁",
        };
        let mut next = None;
        ui.column().fill().children(|ui| {
            ui.row().w_fill().h(29).px(8).gap(4).children(|ui| {
                let file = &self.files[self.index];
                if let Some(old) = &file.old_path {
                    truncated(ui, &format!("{old} → {}", file.path), FONT, t.foreground);
                } else {
                    truncated(ui, &file.path, FONT, t.foreground);
                }
                if matches!(self.source, Source::Working) {
                    let mut side = self.side;
                    let options = sides(&file.status);
                    if options.len() > 1 {
                        if ui.select(&mut side, &options).w(85).small().changed() {
                            next = Some((self.index, Some(side), Load::Compact));
                        }
                    } else {
                        chip(ui, options[0].1, t.muted_foreground);
                    }
                }
                if width > 530. && !plain {
                    ui.text(format_args!("+{}", self.patch.added))
                        .mono()
                        .text_size(12)
                        .text_color(t.success);
                    ui.text(format_args!("−{}", self.patch.removed))
                        .mono()
                        .text_size(12)
                        .text_color(t.danger);
                }
                if !plain {
                    ui.segmented(split)
                        .small()
                        .aria_label("差异视图")
                        .children(|s| {
                            s.item(false, "统一")
                                .icon(IconName::SingleColumn)
                                .icon_only()
                                .tooltip("统一视图");
                            s.item(true, "并排")
                                .icon(IconName::SplitView)
                                .icon_only()
                                .tooltip("并排视图");
                        });
                    let collapse =
                        self.expanded && (!*split || self.patch.folds.iter().all(|f| f.open));
                    if self.loading && !self.patch.lines.is_empty() {
                        ui.spinner().size(14);
                    }
                    if !self.loading
                        && !self.patch.split.changes.is_empty()
                        && icon(
                            ui,
                            if collapse {
                                IconName::CollapseAll
                            } else {
                                IconName::ExpandAll
                            },
                            if collapse {
                                "折叠未修改的代码"
                            } else {
                                "展开未修改的代码"
                            },
                        )
                    {
                        if self.expanded && !collapse {
                            self.fold(None);
                        } else {
                            next = Some((
                                self.index,
                                Some(self.side),
                                if collapse { Load::Compact } else { Load::All },
                            ));
                        }
                    }
                }
                if self.patch.split.changes.len() > 1 {
                    let count = self.patch.split.changes.len();
                    for (back, name, label) in [
                        (true, IconName::ChevronUp, "上一处改动"),
                        (false, IconName::ChevronDown, "下一处改动"),
                    ] {
                        if icon(ui, name, label) {
                            self.scroll.hunk =
                                (self.scroll.hunk + if back { count - 1 } else { 1 }) % count;
                            self.scroll.highlight = true;
                            self.scroll.jump = Some(
                                self.patch
                                    .split
                                    .change(self.scroll.hunk)
                                    .start(*split)
                                    .saturating_sub(2),
                            );
                        }
                    }
                }
                if icon(ui, IconName::Copy, copy_label) && !self.patch.raw.is_empty() {
                    ui.copy_text(&self.patch.raw);
                }
            });
            ui.separator();
            if self.loading && self.patch.lines.is_empty() {
                waiting(ui, "正在读取差异…");
                return;
            }
            if let Some(error) = &self.error {
                ui.column().fill().center().gap(8).p(12).children(|ui| {
                    ui.text(error).text_color(t.danger).selectable();
                    if ui.button("重试").clicked() {
                        next = Some((self.index, Some(self.side), Load::Compact));
                    }
                });
                return;
            }
            if self.patch.lines.is_empty() {
                empty(ui, IconName::File, "没有可显示的文本改动");
                return;
            }
            if self.patch.clipped {
                ui.text("每行最多显示 8 KiB，复制预览时会保留这行超出显示范围的内容")
                    .text_color(t.warning)
                    .text_size(12);
            }
            let two = *split && !plain && !self.patch.split.changes.is_empty();
            let mut toggle = None;
            ui.key((self.id, two), |ui| {
                toggle = draw_patch(ui, &self.patch, &mut self.scroll, two, copy_label);
            });
            if let Some(id) = toggle.filter(|_| !self.loading) {
                if self.expanded {
                    self.fold(Some(id));
                } else {
                    next = Some((
                        self.index,
                        Some(self.side),
                        Load::Gap(self.patch.folds[id].first),
                    ));
                }
            }
        });
        next
    }
}

mod paint;

fn draw_patch(
    ui: &mut Ui<'_>,
    patch: &Patch,
    state: &mut CodeScroll,
    split: bool,
    copy_label: &str,
) -> Option<usize> {
    state.layout(patch, split);
    let view = &patch.split;
    let count = if split { view.len } else { patch.lines.len() };
    let mut extent = 0.0_f32;
    if !ui.input().down || ui.input().pressed {
        state.dragging = false;
    }
    let map = !view.changes.is_empty();
    let width = ui.available_width() - if map { paint::MAP_WIDTH } else { 0. };
    if width != state.width {
        state.width = width;
        state.max = 0.;
    }
    let ribbon = if width > 610. { 48. } else { 30. };
    let column_width = if split { (width - ribbon) / 2. } else { width };
    let digits = patch.largest_number.max(1).ilog10() + 1;
    let number_width = (digits as f32 * 6.5 + 12.).max(if width < 610. { 32. } else { 38. });
    let mut toggle = None;
    let mut first = None;
    let list = ui.row().fill().gap(0).children(|ui| {
        let focus =
            (state.highlight && state.hunk < view.changes.len()).then(|| view.change(state.hunk));
        let list = ui.list(count).row_height(CODE_HEIGHT).fill().show(|ui, i| {
            // CPUI gives us only the rows in the viewport, starting at its top.
            // Translate this window once, then draw consecutive lines per side.
            let rows = if split {
                let (start, tops) = *first.get_or_insert_with(|| (i, view.tops(i, state.visible)));
                tops.map(|top| top + i - start)
            } else {
                [i, i]
            };
            ui.row().fill().gap(0).children(|ui| {
                for side in 0..if split { 2 } else { 1 } {
                    if side == 1 {
                        ui.canvas(ribbon, CODE_HEIGHT)
                            .pointer_events_none()
                            .paint(|p| paint::connector(p, view, rows));
                    }
                    let row = rows[side];
                    let mut cell = paint::Cell {
                        side,
                        row,
                        split,
                        block: None,
                        seam: None,
                        number_width,
                        focused: focus.is_some_and(|b| {
                            if split {
                                b.sides[side].contains(&row)
                            } else {
                                (b.unified..b.unified + b.height(false)).contains(&row)
                            }
                        }),
                    };
                    if split {
                        let k = view.blocks.partition_point(|b| b.sides[side].end <= row);
                        cell.block = view.blocks.get(k).filter(|b| b.sides[side].contains(&row));
                        if k > 0 && !view.rows[side].is_empty() {
                            let prev = &view.blocks[k - 1];
                            if prev.sides[side].is_empty() && prev.sides[side].start == row {
                                cell.seam = Some(prev.tone);
                            }
                        }
                        if let Some(Row::Fold(id)) = view.rows[side].get(row) {
                            let fold = &patch.folds[*id];
                            let title = format!(
                                "{} {} 行未修改的代码",
                                if fold.open { "折叠" } else { "展开" },
                                fold.count
                            );
                            let response = ui
                                .canvas(Sizing::FILL, CODE_HEIGHT)
                                .focusable()
                                .aria_label(&title)
                                .keys(&[Key::Enter])
                                .paint(|p| paint::fold(p, &title));
                            if response.hovered() {
                                ui.set_cursor(cpui::CursorIcon::Pointer);
                            }
                            if response.clicked() || ui.key_pressed_on(&response, Key::Enter) {
                                toggle = Some(*id);
                            }
                            continue;
                        }
                    }
                    let Some(index) = patch.line_index(row, side, split) else {
                        ui.canvas(Sizing::FILL, CODE_HEIGHT)
                            .pointer_events_none()
                            .paint(|p| cell.empty(p));
                        continue;
                    };
                    let line = &patch.lines[index];
                    let range = state
                        .select
                        .and_then(|sel| sel.range(side, row, line, split));
                    let gutter = cell.gutter(line);
                    let response = ui
                        .canvas(Sizing::FILL, CODE_HEIGHT)
                        .focusable()
                        .keys(&[Key::Copy])
                        .aria_label(&line.text)
                        .paint(|p| {
                            let needed = cell.draw(p, line, state.left, range);
                            extent = extent.max(needed - column_width);
                        });
                    if response.hovered() {
                        ui.set_cursor(cpui::CursorIcon::Text);
                        if ui.input().pressed || state.dragging || response.double_clicked() {
                            if let Some((x, _)) = ui.pointer() {
                                let pos = ui.font_system().index_at(
                                    FONT,
                                    &line.text,
                                    cpui::TextDirection::Ltr,
                                    x - response.rect().x - gutter + state.left,
                                );
                                if response.double_clicked() {
                                    state.select = Some(Selection {
                                        side,
                                        start: (row, 0),
                                        end: (row, line.text.len()),
                                    });
                                } else if ui.input().pressed {
                                    state.dragging = true;
                                    state.select = Some(Selection {
                                        side,
                                        start: (row, pos),
                                        end: (row, pos),
                                    });
                                } else if let Some(sel) =
                                    state.select.as_mut().filter(|sel| sel.side == side)
                                {
                                    sel.end = (row, pos);
                                }
                            }
                        }
                    }
                    if ui.key_pressed_on(&response, Key::Copy) {
                        if let Some(sel) = state.select.filter(|s| s.start != s.end) {
                            ui.copy_text(sel.text(patch, split));
                        } else {
                            ui.copy_text(&line.text);
                        }
                    }
                    ui.context_menu(&response).children(|ui| {
                        if ui.menu_item("复制这一行").icon(IconName::Copy).clicked() {
                            ui.copy_text(&line.text);
                        }
                        if ui.menu_item(copy_label).clicked() {
                            ui.copy_text(&patch.raw);
                        }
                    });
                }
            });
        });
        if map {
            let marks = ui
                .canvas(paint::MAP_WIDTH, Sizing::FILL)
                .aria_label("改动位置")
                .paint(|p| paint::overview(p, patch, split, count));
            if marks.hovered() {
                ui.set_cursor(cpui::CursorIcon::Pointer);
            }
            if marks.clicked() {
                if let Some((_, y)) = ui.pointer() {
                    let scale = (marks.rect().h.max(1.) / count as f32).min(CODE_HEIGHT);
                    let pos = ((y - marks.rect().y) / scale) as usize;
                    state.hunk = view.nearest_change(pos, split);
                    state.highlight = true;
                    state.jump = Some(view.change(state.hunk).start(split).saturating_sub(2));
                }
            }
        }
        list
    });
    state.visible = (list.rect().h / CODE_HEIGHT) as usize;
    if let Some(row) = state.jump.take() {
        ui.set_top_row(&list, row, 0);
        state.top = None;
    } else {
        let mut top = ui.top_row(&list).0;
        // At large offsets, division by 19.2 can round an exact row start
        // down to the previous row. CPUI uses integral heights at other text scales.
        if ui.theme().text_scale == 1. && ui.scroll_offset(&list) >= (top + 1) as f32 * CODE_HEIGHT
        {
            top += 1;
        }
        // Near the end, several hunks can share the same clamped scroll
        // position. Preserve the requested hunk until the user scrolls.
        if state
            .top
            .replace(top)
            .is_some_and(|previous| previous != top)
        {
            state.highlight = false;
            state.hunk = view
                .changes
                .partition_point(|&i| view.blocks[i].start(split) <= top + 2)
                .saturating_sub(1);
        }
    }
    state.max = state.max.max(extent);
    state.left = state.left.min(state.max);
    if state.max > 1. {
        if list.hovered() && ui.input().scroll_x != 0. {
            state.left = (state.left - ui.input().scroll_x).clamp(0., state.max);
        }
        ui.row().w_fill().h(18).px(8).children(|ui| {
            ui.slider(&mut state.left, 0.0..=state.max)
                .w_fill()
                .aria_label("水平滚动");
        });
    }
    toggle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_one_side_of_a_reversed_selection_with_unequal_lengths() {
        let patch = Patch::parse(
            "@@ -5,3 +5,2 @@\n-\told\n-remove\n+\tnew\n 结束".into(),
            false,
        );
        let mut selection = Selection {
            side: 1,
            start: (2, 3),
            end: (1, 0),
        };
        assert_eq!(selection.text(&patch, true), "\tnew\n结");
        selection.side = 0;
        selection.start = (3, 3);
        assert_eq!(selection.text(&patch, true), "\told\nremove\n结");
        assert_eq!(selection.text(&patch, false), "\told\nremove\n\tne");
    }

    #[test]
    fn copying_code_across_hunks_skips_shared_headers_and_git_notes() {
        let patch = Patch::parse(
            "@@ -1 +1 @@\n-old\n+first\n@@ -5 +5 @@\n-last\n\\ No newline at end of file\n+second"
                .into(),
            false,
        );
        let mut selection = Selection {
            side: 1,
            start: (0, 0),
            end: (patch.split.rows[1].len() - 1, 6),
        };
        assert_eq!(selection.text(&patch, true), "first\nsecond");
        selection.side = 0;
        selection.end = (2, 4);
        assert_eq!(selection.text(&patch, true), "old\nlast");
        selection.start = (3, 0);
        selection.end = (3, 2);
        assert_eq!(selection.text(&patch, true), "\\ ");
    }

    #[test]
    fn layout_switch_keeps_the_visible_line_and_clears_old_column_selection() {
        let patch = Patch::parse("@@ -1,3 +1,4 @@\n-a\n-b\n+A\n+B\n+C\n end".into(), false);
        let mut scroll = CodeScroll {
            top: Some(6),
            select: Some(Selection {
                side: 0,
                start: (1, 0),
                end: (6, 3),
            }),
            dragging: true,
            ..CodeScroll::default()
        };
        scroll.layout(&patch, true);
        assert_eq!(scroll.jump, Some(3));
        assert!(scroll.select.is_none() && !scroll.dragging);
        // A right-only insertion has no line on its left.
        scroll.top = Some(2);
        scroll.layout(&patch, false);
        assert_eq!(scroll.jump, Some(5));
    }

    #[test]
    fn collapsing_below_the_last_change_keeps_the_end_in_view() {
        let patch = Patch::parse(
            "@@ -1 +1 @@\n-a\n+A\n@@ -50,2 +50,2 @@\n-b\n+B\n end".into(),
            false,
        );
        for split in [true, false] {
            let mut scroll = CodeScroll {
                split,
                ..CodeScroll::default()
            };
            scroll.restore(&patch, Some((1, 180)));
            let count = if split {
                patch.split.len
            } else {
                patch.lines.len()
            };
            assert_eq!(scroll.jump, Some(count - 1));
        }
    }

    #[test]
    fn separates_staged_unstaged_conflicts_and_untracked_sources() {
        assert_eq!(sides(" M"), [("unstaged", "未暂存")]);
        assert_eq!(sides("M "), [("staged", "已暂存")]);
        assert_eq!(sides("MM").len(), 2);
        assert_eq!(sides("??"), [("untracked", "未跟踪")]);
        assert_eq!(sides("AA"), [("unstaged", "冲突")]);
    }
}

#[test]
#[ignore = "本地测量大文件从解析到绘制的时间"]
fn render_large_patch() {
    use cpui::{Context, Offscreen};
    use std::fmt::Write;
    struct Preview {
        patch: Patch,
        scroll: CodeScroll,
    }
    impl App for Preview {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            ui.column().fill().children(|ui| {
                draw_patch(ui, &self.patch, &mut self.scroll, true, "复制补丁");
            });
        }
    }
    let mut raw = String::from("@@ -1,40000 +1,40000 @@\n");
    for prefix in ['-', '+'] {
        for i in 1..=40_000 {
            writeln!(
                &mut raw,
                "{prefix}let item_{i} = read_value({i}, {});",
                if prefix == '-' { "old" } else { "new" }
            )
            .unwrap();
        }
    }
    let mut target = Offscreen::new(1152., 720., 1.).unwrap();
    let mut ctx = Context::new(theme(false));
    let start = Instant::now();
    let patch = Patch::parse(raw, false);
    let parse = start.elapsed();
    assert_eq!(patch.split.len, 40_000);
    let mut app = Preview {
        patch,
        scroll: CodeScroll::default(),
    };
    ctx.frame(&mut target, &mut app);
    let first = start.elapsed();
    let mut samples = vec![];
    for step in 1..=60 {
        app.scroll.jump = Some(step * 666);
        let t = Instant::now();
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);
        samples.push(t.elapsed().as_micros());
        assert_eq!(app.scroll.top, Some(step * 666));
    }
    samples.sort_unstable();
    let nodes = ctx.accessibility().nodes;
    assert!(
        nodes.len() < 300,
        "Only visible lines should create UI nodes"
    );
    // The split view starts with the first source line, without a Git @@ header.
    let expected = format!("let item_{} =", app.scroll.top.unwrap() + 1);
    assert_eq!(
        nodes
            .iter()
            .filter(|(_, n)| n.label().is_some_and(|l| l.starts_with(&expected)))
            .count(),
        2
    );
    println!("80,000 changed lines · parse {parse:?}, parse + first frame {first:?}, jump + repaint median {} µs, p95 {} µs, {} nodes", samples[30], samples[57], nodes.len());
}
