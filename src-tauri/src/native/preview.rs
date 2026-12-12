use super::*;
use diff::{Kind, Line, Patch};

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
    select: Option<Selection>,
    dragging: bool,
    width: f32,
}

impl CodeScroll {
    fn layout(&mut self, patch: &Patch, split: bool) {
        if self.split == split {
            return;
        }
        // Layouts share line indices. Map the first visible line only when
        // switching views, including a switch through the Settings dialog.
        if let Some(row) = self.top.take() {
            self.jump = if split {
                patch
                    .pairs
                    .iter()
                    .position(|pair| pair.contains(&Some(row)))
            } else {
                patch.pairs.get(row).and_then(|pair| pair[0].or(pair[1]))
            };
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
                    self.show_file(0, None, false);
                }
            }
            Err(e) => v.error = Some(e.message),
        }
    }

    fn show_file(&mut self, index: usize, side: Option<&'static str>, expanded: bool) {
        let id = self.serial();
        let Some(v) = self.viewer.as_mut() else {
            return;
        };
        let file = &v.files[index];
        v.index = index;
        v.id = id;
        v.expanded = expanded;
        v.loading = true;
        v.error = None;
        v.patch = Patch::default();
        v.scroll = CodeScroll::default();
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
        v.side = side;
        self.jobs.read_latest(
            &mut v.request,
            move |s| {
                let text = match source {
                    Source::Commit(c) => s.commit_diff(&path, &c.hash, &name, expanded)?,
                    Source::Stash(e) => {
                        s.stash_diff_at(&path, &e.reference, &name, Some(&e.hash))?
                    }
                    Source::Working => s.working_diff(&path, &name, side)?,
                    Source::Compare { head, target } => {
                        s.compare_diff(&path, &head, &target, &name)?
                    }
                };
                Ok(Patch::parse(text, side == "untracked"))
            },
            move |app, r| {
                let Some(viewer) = app.viewer.as_mut() else {
                    return;
                };
                viewer.loading = false;
                match r {
                    Ok(patch) => viewer.patch = patch,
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
        let mut close = !working && ui.take_key(Key::Escape);
        let mut next = None;
        let mut retry = false;
        let narrow = width < 640.;
        ui.row()
            .w_fill()
            .h(38)
            .px(10)
            .gap(5)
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
                let detail = if let Source::Commit(c) = &v.source {
                    let parents = if c.parents.is_empty() {
                        "无".into()
                    } else {
                        c.parents.join(" · ")
                    };
                    format!(
                        "{}\n{} · {}\n{}\n父提交  {}",
                        c.subject,
                        c.author,
                        time(&c.date),
                        c.hash,
                        parents
                    )
                } else {
                    title.clone()
                };
                ui.text(&title)
                    .font_semibold()
                    .w_fill()
                    .truncate()
                    .tooltip(&detail);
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
                if ui.select(&mut chosen, &items).w_fill().changed() {
                    next = Some((chosen, None, false));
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
                    .min(145)
                    .max(380)
                    .min_rest(425)
                    .first(|ui| {
                        let mut clicked = None;
                        ui.column().fill().bg(t.muted).children(|ui| {
                            let list =
                                ui.list(v.files.len()).fill().row_height(31).show(|ui, i| {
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
                                    let row = ui
                                        .canvas(Sizing::FILL, 31)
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
                                                (10., 8.),
                                                file.status.trim(),
                                                color,
                                            );
                                            let font = Font::ui(12.);
                                            let (dir, name) = file
                                                .path
                                                .rsplit_once('/')
                                                .unwrap_or(("", file.path.as_str()));
                                            let title = fit(p, font, name, w - 41.);
                                            let end = 40. + p.measure(font, &title);
                                            p.text(font, (32., 7.), title, t.foreground);
                                            if !dir.is_empty() && w - end > 30. {
                                                let small = Font::ui(11.);
                                                p.text(
                                                    small,
                                                    (end, 8.),
                                                    fit(p, small, dir, w - end - 6.),
                                                    t.muted_foreground,
                                                );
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
                                    if row.hovered() {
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
                                });
                            if let Some(i) = clicked {
                                ui.scroll_to_row(&list, i);
                                v.focus_file = Some(i);
                            }
                        });
                        if let Some(i) = clicked.filter(|i| *i != v.index) {
                            next = Some((i, None, false));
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
        } else if let Some((i, side, expanded)) = next {
            self.show_file(i, side, expanded);
        }
    }
}

const CODE_HEIGHT: f32 = 22.;
const FONT: Font = Font::mono(12.5);

impl Viewer {
    fn code(
        &mut self,
        ui: &mut Ui<'_>,
        split: &mut bool,
    ) -> Option<(usize, Option<&'static str>, bool)> {
        let width = ui.available_width();
        let t = ui.theme();
        let file = &self.files[self.index];
        let plain = self.side == "untracked";
        let copy_label = match self.source {
            Source::Working | Source::Stash(_) => "复制预览",
            Source::Commit(_) | Source::Compare { .. } => "复制补丁",
        };
        let mut next = None;
        ui.column().fill().children(|ui| {
            ui.row().w_fill().h(37).px(8).gap(5).children(|ui| {
                ui.text(&file.path)
                    .mono()
                    .text_size(12)
                    .w_fill()
                    .truncate()
                    .tooltip(&file.path);
                if matches!(self.source, Source::Working) {
                    let mut side = self.side;
                    let options = sides(&file.status);
                    if options.len() > 1 {
                        if ui.select(&mut side, &options).w(85).small().changed() {
                            next = Some((self.index, Some(side), false));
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
                    if matches!(self.source, Source::Commit(_))
                        && icon(
                            ui,
                            if self.expanded {
                                IconName::CollapseAll
                            } else {
                                IconName::ExpandAll
                            },
                            if self.expanded {
                                "折叠未修改的代码"
                            } else {
                                "展开未修改的代码"
                            },
                        )
                    {
                        next = Some((self.index, None, !self.expanded));
                    }
                }
                if self.patch.hunks.len() > 1 {
                    let count = self.patch.hunks.len();
                    for (back, name, label) in [
                        (true, IconName::ChevronUp, "上一处改动"),
                        (false, IconName::ChevronDown, "下一处改动"),
                    ] {
                        if icon(ui, name, label) {
                            self.scroll.hunk =
                                (self.scroll.hunk + if back { count - 1 } else { 1 }) % count;
                            self.scroll.jump =
                                Some(self.patch.hunks[self.scroll.hunk][*split as usize]);
                        }
                    }
                }
                if icon(ui, IconName::Copy, copy_label) && !self.patch.raw.is_empty() {
                    ui.copy_text(&self.patch.raw);
                }
            });
            ui.separator();
            if self.loading {
                waiting(ui, "正在读取差异…");
                return;
            }
            if let Some(error) = &self.error {
                ui.column().fill().center().gap(8).p(12).children(|ui| {
                    ui.text(error).text_color(t.danger).selectable();
                    if ui.button("重试").clicked() {
                        next = Some((self.index, Some(self.side), self.expanded));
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
            let two = *split && !plain;
            ui.key((self.id, two), |ui| {
                draw_patch(ui, &self.patch, &mut self.scroll, two, copy_label)
            });
        });
        next
    }
}

fn draw_patch(
    ui: &mut Ui<'_>,
    patch: &Patch,
    state: &mut CodeScroll,
    split: bool,
    copy_label: &str,
) {
    state.layout(patch, split);
    let count = if split {
        patch.pairs.len()
    } else {
        patch.lines.len()
    };
    let mut extent = 0.0_f32;
    if !ui.input().down || ui.input().pressed {
        state.dragging = false;
    }
    let width = ui.available_width();
    if width != state.width {
        state.width = width;
        state.max = 0.;
    }
    let list = ui.list(count).row_height(CODE_HEIGHT).fill().show(|ui, i| {
        ui.row().fill().children(|ui| {
            let common = split
                && patch.pairs[i][0]
                    .is_some_and(|n| matches!(patch.lines[n].kind, Kind::Hunk | Kind::Note));
            for side in 0..if split && !common { 2 } else { 1 } {
                let Some(index) = patch.line_index(i, side, split) else {
                    let fill = ui.theme().muted;
                    ui.row().fill().bg(fill).children(|_| {});
                    continue;
                };
                let line = &patch.lines[index];
                let range = state.select.and_then(|sel| sel.range(side, i, line, split));
                let gutter = gutter(line, split);
                // A new virtual row's canvas initially reports zero width.
                // Measure overflow against the current column, not that stale size.
                let column_width = if split && !common { width / 2. } else { width };
                let response = ui
                    .canvas(Sizing::FILL, CODE_HEIGHT)
                    .focusable()
                    .keys(&[Key::Copy])
                    .aria_label(&line.text)
                    .paint(|p| {
                        let needed = draw_line(p, line, split, side, state.left, range);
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
                                    start: (i, 0),
                                    end: (i, line.text.len()),
                                });
                            } else if ui.input().pressed {
                                state.dragging = true;
                                state.select = Some(Selection {
                                    side,
                                    start: (i, pos),
                                    end: (i, pos),
                                });
                            } else if let Some(sel) =
                                state.select.as_mut().filter(|sel| sel.side == side)
                            {
                                sel.end = (i, pos);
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
    if let Some(row) = state.jump.take() {
        ui.set_top_row(&list, row, 0);
        state.top = None;
    } else {
        let top = ui.top_row(&list).0;
        // Near the end, several hunks can share the same clamped scroll
        // position. Preserve the requested hunk until the user scrolls.
        if state
            .top
            .replace(top)
            .is_some_and(|previous| previous != top)
        {
            state.hunk = patch
                .hunks
                .partition_point(|rows| rows[split as usize] <= top)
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
}

fn gutter(line: &Line, split: bool) -> f32 {
    match line.kind {
        Kind::Hunk | Kind::Note => 10.,
        Kind::Plain => 48.,
        _ if split => 48.,
        _ => 82.,
    }
}

fn draw_line(
    p: &mut Painter<'_>,
    line: &Line,
    split: bool,
    side: usize,
    left: f32,
    selection: Option<std::ops::Range<usize>>,
) -> f32 {
    let t = *p.theme();
    let (w, h) = p.size();
    let change = match line.kind {
        Kind::Add => Some(t.success),
        Kind::Delete => Some(t.danger),
        _ => None,
    };
    let meta = matches!(line.kind, Kind::Hunk | Kind::Note);
    let bg = change.map_or(if meta { t.muted } else { t.background }, |c| {
        t.background.mix(c, if t.is_dark() { 0.16 } else { 0.09 })
    });
    p.rect(Rect::new(0., 0., w, h), bg);
    let gutter = gutter(line, split);
    let x = gutter - left;
    let color = match line.kind {
        Kind::Hunk => t.accent,
        Kind::Note => t.muted_foreground,
        _ => t.foreground,
    };
    let mut mark = |range: &std::ops::Range<usize>, color| {
        let start = x + p.measure(FONT, &line.text[..range.start]);
        let end = x + p.measure(FONT, &line.text[..range.end]);
        p.rounded(Rect::new(start, 1., end - start, h - 2.), 2., color);
    };
    if let Some(fg) = change {
        for range in &line.marks {
            mark(range, bg.mix(fg, 0.22));
        }
    }
    if let Some(range) = selection {
        mark(&range, bg.mix(t.accent, 0.32));
    }
    p.text(FONT, (x, 3.), &line.text, color);
    if split && line.kind == Kind::Hunk && x + p.measure(FONT, &line.text) < w / 2. - 72. {
        p.text(
            Font::ui(11.),
            (w / 2. - 48., 3.5),
            "修改前",
            t.muted_foreground,
        );
        p.line((w / 2. + 0.5, 4.), (w / 2. + 0.5, h - 4.), 1., t.border);
        p.text(
            Font::ui(11.),
            (w / 2. + 14., 3.5),
            "修改后",
            t.muted_foreground,
        );
    }
    if !meta {
        let gutter_bg = if let Some(fg) = change {
            bg.mix(fg, 0.065)
        } else {
            bg
        };
        p.rect(Rect::new(0., 0., gutter - 5., h), gutter_bg);
        let ink = change.unwrap_or(t.muted_foreground);
        let mut number = |at: f32, value: Option<usize>| {
            if let Some(value) = value {
                p.text(Font::mono(10.5), (at, 4.), format_args!("{value:>5}"), ink);
            }
        };
        if !split || side == 0 {
            number(1., line.old);
        }
        if !split || side == 1 {
            number(
                if split || line.kind == Kind::Plain {
                    1.
                } else {
                    34.
                },
                line.new,
            );
        }
        if let Some(fg) = change {
            p.text(
                Font::mono(11.),
                (gutter - 13., 3.5),
                if line.kind == Kind::Add { "+" } else { "−" },
                fg,
            );
        }
    }
    if split && side == 1 {
        p.line((0.5, 0.), (0.5, h), 1., t.border);
    }
    gutter + p.measure(FONT, &line.text) + 12.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_one_side_of_a_reversed_selection_and_skips_alignment_gaps() {
        let patch = Patch::parse(
            "@@ -5,3 +5,2 @@\n-\told\n-remove\n+\tnew\n 结束".into(),
            false,
        );
        let mut selection = Selection {
            side: 1,
            start: (3, 3),
            end: (1, 0),
        };
        assert_eq!(selection.text(&patch, true), "\tnew\n结");
        selection.side = 0;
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
            start: (1, 0),
            end: (patch.pairs.len() - 1, 6),
        };
        assert_eq!(selection.text(&patch, true), "first\nsecond");
        selection.side = 0;
        selection.end = (3, 4);
        assert_eq!(selection.text(&patch, true), "old\nlast");
        selection.start = (2, 0);
        selection.end = (2, 2);
        assert_eq!(selection.text(&patch, true), "@@");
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
        assert_eq!(scroll.jump, Some(4));
        assert!(scroll.select.is_none() && !scroll.dragging);
        // A right-only insertion has no line on its left.
        scroll.top = Some(3);
        scroll.layout(&patch, false);
        assert_eq!(scroll.jump, Some(5));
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
            ui.column()
                .fill()
                .children(|ui| draw_patch(ui, &self.patch, &mut self.scroll, true, "复制补丁"));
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
    assert_eq!(patch.pairs.len(), 40_001);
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
    }
    samples.sort_unstable();
    let nodes = ctx.accessibility().nodes;
    assert!(
        nodes.len() < 300,
        "Only visible lines should create UI nodes"
    );
    assert!(nodes
        .iter()
        .any(|(_, n)| n.label().is_some_and(|l| l.contains("item_39960"))));
    println!("80,000 changed lines · parse {parse:?}, parse + first frame {first:?}, jump + repaint median {} µs, p95 {} µs, {} nodes", samples[30], samples[57], nodes.len());
}
