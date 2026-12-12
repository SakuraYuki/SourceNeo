use super::*;

const HEIGHT: f32 = 32.;
const FIELDS: [(usize, &str); 4] = [(0, "提交说明"), (1, "作者"), (2, "SHA"), (3, "文件路径")];

#[derive(Default)]
pub struct Feed {
    rows: Vec<Row>,
    lanes: Lanes,
    width: usize,
    snapshot: String,
    pub all: bool,
    has_more: bool,
    shallow: bool,
    pub loading: bool,
    error: Option<String>,
    search: String,
    field: usize,
    due: Option<Instant>,
    focus: bool,
    focus_row: Option<usize>,
    request: Arc<()>,
    pub scroll: f32,
    pub restore: bool,
    restore_count: usize,
}

#[derive(Default)]
struct Lanes {
    // An occupied lane names a real parent that has not been drawn yet.
    pending: Vec<Option<(String, usize)>>,
    next: usize,
}
struct Row {
    commit: Commit,
    date: String,
    lane: usize,
    color: usize,
    incoming: bool,
    through: Vec<(usize, usize)>,
    parents: Vec<(usize, usize)>,
}

impl Lanes {
    fn free(&mut self) -> usize {
        if let Some(n) = self.pending.iter().position(Option::is_none) {
            return n;
        }
        self.pending.push(None);
        self.pending.len() - 1
    }

    fn place(&mut self, commit: Commit) -> Row {
        let lane = self
            .pending
            .iter()
            .position(|l| l.as_ref().is_some_and(|(hash, _)| hash == &commit.hash))
            .unwrap_or_else(|| self.free());
        let current = self.pending[lane].take();
        let incoming = current.is_some();
        let color = current.map(|(_, c)| c).unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        let through = self
            .pending
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.as_ref().map(|(_, c)| (i, *c)))
            .collect();
        let mut parents = Vec::new();
        for (i, hash) in commit.parents.iter().enumerate() {
            let index = self
                .pending
                .iter()
                .position(|l| l.as_ref().is_some_and(|(h, _)| h == hash))
                .unwrap_or_else(|| if i == 0 { lane } else { self.free() });
            let target = self.pending[index].get_or_insert_with(|| {
                let c = if i == 0 {
                    color
                } else {
                    self.next += 1;
                    self.next - 1
                };
                (hash.clone(), c)
            });
            parents.push((index, target.1));
        }
        while self.pending.last().is_some_and(Option::is_none) {
            self.pending.pop();
        }
        let date = time(&commit.date);
        Row {
            commit,
            date,
            lane,
            color,
            incoming,
            through,
            parents,
        }
    }
}

impl Feed {
    pub fn count(&self) -> usize {
        self.rows.len()
    }

    pub fn append(&mut self, page: HistoryPage) {
        self.snapshot = page.snapshot;
        self.has_more = page.has_more;
        self.shallow = page.shallow;
        for commit in page.commits {
            let row = if self.search.trim().is_empty() {
                self.lanes.place(commit)
            } else {
                // A search drops intermediate commits. Drawing a graph between
                // those unrelated rows would be both misleading and expensive.
                Row {
                    date: time(&commit.date),
                    commit,
                    lane: 0,
                    color: 0,
                    incoming: false,
                    through: vec![],
                    parents: vec![],
                }
            };
            self.width = self.width.max(row.lane + 1).max(self.lanes.pending.len());
            self.rows.push(row);
        }
    }

    pub fn invalidate(&mut self) {
        self.request = Arc::default();
        self.loading = false;
        self.snapshot.clear();
    }

    pub fn cached(&self) -> bool {
        !self.snapshot.is_empty() && self.error.is_none() && self.due.is_none() && !self.loading
    }
}

impl Desktop {
    pub fn history_request(&mut self, more: bool, keep_scroll: bool) {
        let feed = &mut self.feed;
        feed.loading = true;
        feed.error = None;
        feed.due = None;
        let path = self.selected.clone();
        let all = self.prefs.all_branches;
        let query = HistoryQuery {
            field: ["message", "author", "sha", "file"][feed.field].into(),
            text: feed.search.trim().into(),
        };
        if !more {
            feed.all = all;
            feed.restore_count = if keep_scroll { feed.rows.len() } else { 0 };
            if !keep_scroll {
                feed.scroll = 0.;
            }
            feed.restore = true;
            feed.snapshot.clear();
            feed.rows.clear();
            feed.focus_row = None;
            feed.lanes = Lanes::default();
            feed.has_more = false;
            feed.width = 0;
        }
        let snapshot = more.then(|| feed.snapshot.clone());
        let offset = feed.rows.len();
        self.jobs.read_latest(
            &mut feed.request,
            move |s| s.history_page(&path, all, snapshot.as_deref(), offset, query),
            move |app, result| {
                app.feed.loading = false;
                match result {
                    Ok(page) => {
                        app.feed.append(page);
                        if app.feed.has_more && app.feed.rows.len() < app.feed.restore_count {
                            app.history_request(true, true);
                        } else {
                            app.feed.restore_count = 0;
                        }
                    }
                    Err(error)
                        if error.kind == "snapshot" && more && app.feed.restore_count == 0 =>
                    {
                        // The user can leave history open past the ten-minute
                        // snapshot lifetime. Never append a new page to old refs.
                        app.history_request(false, true);
                        app.feed.restore_count = offset + 100;
                    }
                    Err(error) => {
                        app.feed.error = Some(error.message);
                        app.feed.restore_count = 0;
                    }
                }
            },
        );
    }

    pub fn search_history(&mut self) {
        if self.tab != Tab::History {
            self.show_tab(Tab::History);
        } else if let Some(viewer) = &mut self.viewer {
            viewer.full = false;
        }
        self.feed.focus = true;
    }

    pub fn history_ui(&mut self, ui: &mut Ui<'_>) {
        let width = ui.available_width();
        let mut query_changed = false;
        let mut load = false;
        ui.row().w_fill().h(38).px(10).gap(6).children(|ui| {
            if ui.select(&mut self.feed.field, &FIELDS).w(94).changed()
                && !self.feed.search.is_empty()
            {
                query_changed = true;
            }
            let response = ui
                .text_input(&mut self.feed.search)
                .w_fill()
                .icon(IconName::Search)
                .placeholder("搜索提交历史")
                .clearable()
                .aria_label("搜索提交历史")
                .response();
            if self.feed.focus {
                ui.focus(&response);
                self.feed.focus = false;
            }
            if response.focused() && ui.take_key(Key::Escape) && !self.feed.search.is_empty() {
                self.feed.search.clear();
                query_changed = true;
            }
            if response.changed() {
                query_changed = true;
            }
            if response.submitted() {
                load = true;
            }
            if width > 630. {
                ui.text(format_args!(
                    "{}{} 条",
                    self.feed.count(),
                    if self.feed.has_more { "+" } else { "" }
                ))
                .muted()
                .text_size(12);
                if self.feed.shallow {
                    ui.badge("浅克隆").warning();
                }
            }
            if ui
                .checkbox(&mut self.prefs.all_branches, "全部分支")
                .changed()
            {
                load = true;
                self.feeds.clear();
            }
        });
        if query_changed {
            // During the debounce, no click may open or page through the old query.
            self.feed = Feed {
                search: std::mem::take(&mut self.feed.search),
                field: self.feed.field,
                due: Some(Instant::now() + Duration::from_millis(280)),
                ..Feed::default()
            };
            self.viewer = None;
        }
        if let Some(due) = self.feed.due {
            if self.feed.search.is_empty() || Instant::now() >= due {
                load = true;
            } else {
                ui.request_repaint_after(due.saturating_duration_since(Instant::now()));
            }
        }
        if load {
            self.viewer = None;
            self.history_request(false, false);
        }
        if let Some(error) = &self.feed.error {
            let mut retry = false;
            let danger = ui.theme().danger;
            ui.row().w_fill().px(12).py(6).gap(10).children(|ui| {
                ui.text(error)
                    .w_fill()
                    .line_clamp(3)
                    .text_color(danger)
                    .selectable();
                retry = ui.button("重新加载").clicked();
            });
            if retry {
                self.history_request(false, true);
            }
        }
        if self.feed.rows.is_empty() {
            if self.feed.loading || self.feed.due.is_some() {
                waiting(ui, "正在读取提交…");
            } else if self.feed.error.is_none() {
                empty(
                    ui,
                    IconName::History,
                    if self.feed.search.is_empty() {
                        "这个分支还没有提交"
                    } else {
                        "没有匹配的提交"
                    },
                );
            }
            return;
        }
        let graph_width = if self.feed.search.trim().is_empty() {
            (self.feed.width as f32 * 16. + 19.).clamp(52., (width * 0.28).max(52.))
        } else {
            0.
        };
        let labels = ui.theme();
        ui.canvas(Sizing::FILL, 24).paint(|p| {
            let (w, h) = p.size();
            let (author, date, sha) = columns(w);
            p.rect(Rect::new(0., 0., w, h), labels.muted);
            let mut title = |x, name| {
                p.text(
                    Font::ui(11.).weight(cpui::FontWeight(500)),
                    (x, 4.5),
                    name,
                    labels.muted_foreground,
                )
            };
            if graph_width > 0. {
                title(13., "拓扑");
            }
            title(graph_width + 10., "提交说明");
            if author > 0. {
                title(sha + 82., "作者");
            }
            if date > 0. {
                title(w - date, "提交时间");
            }
            title(sha, "SHA");
        });
        let count = self.feed.rows.len();
        let mut choose = None;
        let mut more = false;
        let selected = self.viewer.as_ref().and_then(|v| v.source.hash());
        let list = ui.list(count + 1).fill().row_height(HEIGHT).show(|ui, i| {
            if i == count {
                ui.row().fill().center().children(|ui| {
                    if self.feed.loading {
                        ui.spinner();
                    } else if self.feed.has_more && count < 5000 {
                        more = ui
                            .button("加载更早的 100 条提交")
                            .icon(IconName::ChevronDown)
                            .ghost()
                            .small()
                            .clicked();
                    } else {
                        ui.text(if self.feed.has_more {
                            "已显示 5,000 条，请缩小搜索范围"
                        } else if self.feed.shallow {
                            "已到达浅克隆边界"
                        } else {
                            "已显示全部提交"
                        })
                        .muted()
                        .text_sm();
                    }
                });
                return;
            }
            let row = &self.feed.rows[i];
            let c = &row.commit;
            let pointer = ui.pointer();
            let mut tooltip = None;
            let response = ui
                .canvas(Sizing::FILL, HEIGHT)
                .focusable()
                .keys(&[Key::Enter, Key::Up, Key::Down])
                .aria_label(format_args!(
                    "{} {} {} {}",
                    c.subject, c.hash, c.author, row.date
                ))
                .paint(|p| {
                    tooltip = row.draw(
                        p,
                        graph_width,
                        self.feed.width,
                        selected == Some(c.hash.as_str()),
                        pointer,
                    );
                });
            if self.feed.focus_row == Some(i) {
                ui.focus(&response);
                self.feed.focus_row = None;
            }
            if let Some(text) = tooltip {
                ui.tooltip(&response, text);
            }
            if response.clicked() || ui.key_pressed_on(&response, Key::Enter) {
                choose = Some(i);
            }
            if ui.key_pressed_on(&response, Key::Up) {
                choose = Some(i.saturating_sub(1));
            }
            if ui.key_pressed_on(&response, Key::Down) {
                choose = Some((i + 1).min(count - 1));
            }
            ui.context_menu(&response).children(|ui| {
                if ui.menu_item("查看改动").icon(IconName::Compare).clicked() {
                    choose = Some(i);
                }
                if ui.menu_item("复制提交 SHA").icon(IconName::Copy).clicked() {
                    ui.copy_text(&c.hash);
                }
                if ui.menu_item("复制提交说明").clicked() {
                    ui.copy_text(&c.subject);
                }
            });
        });
        if self.feed.restore && self.feed.restore_count == 0 {
            ui.set_scroll_offset(&list, self.feed.scroll);
            self.feed.restore = false;
        } else if !self.feed.restore {
            self.feed.scroll = ui.scroll_offset(&list);
        }
        if more {
            self.history_request(true, false);
        }
        if let Some(i) = choose {
            self.feed.focus_row = Some(i);
            ui.scroll_to_row(&list, i);
            self.inspect(Source::Commit(self.feed.rows[i].commit.clone()));
        }
    }
}

fn columns(w: f32) -> (f32, f32, f32) {
    let date = if w >= 560. { 154. } else { 0. };
    let author = if w >= 690. { 106. } else { 0. };
    (author, date, w - author - date - 82.)
}

impl Row {
    fn draw<'a>(
        &'a self,
        p: &mut Painter<'_>,
        graph: f32,
        lanes: usize,
        selected: bool,
        pointer: Option<(f32, f32)>,
    ) -> Option<&'a str> {
        let (w, h) = p.size();
        let t = *p.theme();
        let bg = if selected {
            t.background.mix(t.accent, 0.12)
        } else if p.response().hovered() {
            t.muted
        } else {
            t.background
        };
        p.rect(Rect::new(0., 0., w, h), bg);
        p.line((0., h - 0.5), (w, h - 0.5), 1., bg.mix(t.border, 0.55));
        let (author, date, sha) = columns(w);
        let font = Font::ui(13.);
        let c = &self.commit;
        if graph > 0. {
            // Each column must have the same x coordinate across commits.
            let spacing = ((graph - 24.) / lanes.saturating_sub(1).max(1) as f32).min(16.);
            let x = |n: usize| 17. + n as f32 * spacing;
            let colors = [
                t.accent,
                Color::hex(0x9364df),
                t.success,
                Color::hex(0xd07830),
                Color::hex(0x349baf),
                t.danger,
            ];
            let color = |i: usize| colors[i % colors.len()];
            let pos = x(self.lane);
            for &(index, col) in &self.through {
                p.line((x(index), 0.), (x(index), h), 1.7, color(col));
            }
            if self.incoming {
                p.line((pos, 0.), (pos, h / 2.), 1.7, color(self.color));
            }
            for &(index, col) in &self.parents {
                let mut path = cpui::Path::new();
                path.move_to(pos, h / 2.)
                    .cubic_to(pos, h - 3., x(index), h / 2. + 3., x(index), h);
                p.stroke_path(&path, cpui::StrokeStyle::new(1.7), color(col));
            }
            let r = if self.parents.len() > 1 { 5. } else { 4. };
            p.rounded(
                Rect::new(pos - r, h / 2. - r, r * 2., r * 2.),
                r,
                color(self.color),
            );
            if self.parents.len() < 2 {
                p.rounded(Rect::new(pos - 2., h / 2. - 2., 4., 4.), 2., bg);
            }
        }
        let rect = p.response().rect();
        let hover = pointer.filter(|_| p.response().hovered());
        let mut tooltip = None;
        let mut check = |area: Rect, shown: &str, full: &'a str| {
            if shown != full && hover.is_some_and(|(x, y)| area.contains(x - rect.x, y - rect.y)) {
                tooltip = Some(full);
            }
        };
        let mut left = graph + 10.;
        for reference in &c.refs {
            if sha - left < 160. {
                break;
            }
            let tag = reference.starts_with("refs/tags/");
            let remote = reference.starts_with("refs/remotes/");
            let label = reference
                .trim_start_matches("refs/heads/")
                .trim_start_matches("refs/remotes/")
                .trim_start_matches("refs/tags/");
            let fg = if tag {
                t.warning
            } else if remote {
                t.success
            } else {
                t.accent
            };
            let font = Font::ui(11.).weight(cpui::FontWeight(500));
            let value = fit(p, font, label, (sha - left - 120.).min(130.));
            let len = p.measure(font, &value) + 14.;
            let badge = Rect::new(left, 7., len, 18.);
            check(badge, &value, label);
            p.rounded(badge, 4., bg.mix(fg, 0.115));
            p.text(font, (left + 7., 8.5), value, fg);
            left += len + 5.;
        }
        let subject = Rect::new(left, 7., sha - left - 12., 18.);
        let value = fit(p, font, &c.subject, subject.w);
        check(subject, &value, &c.subject);
        p.text(font, (subject.x, subject.y), value, t.foreground);
        p.text(
            Font::mono(11.5),
            (sha, 8.),
            short(&c.hash),
            t.muted_foreground,
        );
        if author > 0. {
            let area = Rect::new(sha + 82., 7.5, author - 10., 17.);
            let font = Font::ui(12.);
            let value = fit(p, font, &c.author, area.w);
            check(area, &value, &c.author);
            p.text(font, (area.x, area.y), value, t.muted_foreground);
        }
        if date > 0. {
            p.text(
                Font::mono(11.5),
                (w - date, 8.),
                &self.date,
                t.muted_foreground,
            );
        }
        tooltip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_tooltip_only_shows_the_clipped_field_under_the_pointer() {
        struct History(Row, Option<String>);
        impl App for History {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let pointer = ui.pointer();
                ui.canvas(720, HEIGHT).paint(|p| {
                    self.1 = self.0.draw(p, 52., 1, false, pointer).map(str::to_owned);
                });
            }
        }
        let branch = "feature/".repeat(10);
        let commit = Commit {
            hash: "a".repeat(40),
            subject: "提交说明".repeat(12),
            author: "提交作者".repeat(6),
            date: String::new(),
            parents: vec![],
            refs: vec![format!("refs/heads/{branch}")],
        };
        let mut app = History(Lanes::default().place(commit), None);
        let mut ctx = cpui::Context::new(theme(false));
        let mut target = cpui::Offscreen::new(720., HEIGHT, 1.).unwrap();
        ctx.frame(&mut target, &mut app);
        let mut hover = |x, app: &mut History| {
            ctx.input.pointer = Some((x, HEIGHT / 2.));
            ctx.frame(&mut target, app);
            app.1.clone()
        };
        assert_eq!(hover(18., &mut app), None);
        assert_eq!(hover(70., &mut app), Some(branch));
        assert_eq!(hover(235., &mut app), Some(app.0.commit.subject.clone()));
        assert_eq!(hover(390., &mut app), None);
        assert_eq!(hover(470., &mut app), Some(app.0.commit.author.clone()));
        app.0.commit.subject = "已更新".into();
        assert_eq!(hover(235., &mut app), None);
    }

    #[test]
    fn merge_parents_rejoin_across_pages_without_crossing_unrelated_roots() {
        let mut lanes = Lanes::default();
        let mut row = |id: &str, parents: &[&str]| {
            lanes.place(Commit {
                hash: id.into(),
                parents: parents.iter().map(|h| h.to_string()).collect(),
                subject: String::new(),
                author: String::new(),
                date: String::new(),
                refs: vec![],
            })
        };
        let merge = row("merge", &["a", "b", "c"]);
        assert_eq!(merge.parents.len(), 3);
        let first = row("a", &["base"]);
        let second = row("b", &["base"]);
        let third = row("c", &["base"]);
        assert_eq!(first.through.len(), 2);
        assert_eq!(merge.parents[1].0, second.lane);
        assert_eq!(second.parents, first.parents);
        assert_eq!(third.parents, first.parents);
        let root = row("base", &[]);
        assert!(root.incoming && root.through.is_empty() && root.parents.is_empty());
        assert!(!row("other", &[]).incoming);
    }
}
