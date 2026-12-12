use super::*;
use dialogs::Confirm;
use operations::stage;
use std::borrow::Cow;

fn stash_columns<'a>(
    branch: &'a str,
    message: &'a str,
    width: f32,
) -> (Cow<'a, str>, Option<&'a str>) {
    if branch.is_empty() {
        (Cow::Borrowed(message), None)
    } else if width > 690. {
        (Cow::Borrowed(message), Some(branch))
    } else {
        (Cow::Owned(format!("{branch} · {message}")), None)
    }
}

impl Desktop {
    pub fn window(&mut self, ui: &mut Ui<'_>) {
        let (width, height) = ui.window_size();
        let t = ui.theme();
        let inset = ui.title_bar_insets();
        let synced = self
            .statuses
            .values()
            .filter(|s| s.kind == StatusKind::Synced)
            .count();
        let needs = self.failures.len() + self.statuses.len() - synced;
        let running = self.batch.as_ref().is_some_and(Batch::running);
        ui.column().fill().children(|ui| {
            ui.row()
                .w_fill()
                .h(inset.height.max(38.))
                .pl(inset.left + 9.)
                .pr(inset.right + 9.)
                .gap(6)
                .drag_window()
                .bg(t.muted)
                .children(|ui| {
                    ui.image(&self.logo).size(20, 20).alt("SourceNeo");
                    ui.text("SourceNeo").text_size(13).font_semibold();
                    if !self.repos.is_empty() {
                        ui.vertical_separator();
                        if width - inset.left - inset.right > 820. {
                            chip(ui, format_args!("{synced} 已同步"), t.success);
                        }
                        if ui
                            .button(format_args!("{} 需关注", needs))
                            .icon(IconName::Details)
                            .ghost()
                            .disabled(needs == 0)
                            .clicked()
                        {
                            self.open(Dialog::Attention);
                        }
                    }
                    ui.spacer();
                    if let Some(batch) = &self.batch {
                        let label = if batch.running() {
                            format!("任务 {}/{}", batch.completed(), batch.items.len())
                        } else {
                            "任务结果".into()
                        };
                        if ui.button(label).icon(IconName::List).ghost().clicked() {
                            self.open(Dialog::Batch);
                        }
                    }
                    if icon(
                        ui,
                        if self.prefs.stacked {
                            IconName::Sidebar
                        } else {
                            IconName::PanelBottom
                        },
                        "切换左右或上下布局",
                    ) {
                        self.prefs.stacked = !self.prefs.stacked;
                    }
                    if icon(ui, IconName::Gear, "设置") {
                        self.settings();
                    }
                    if !self.repos.is_empty() {
                        if icon(ui, IconName::Refresh, "刷新本地状态和历史") {
                            self.reload();
                        }
                        if ui
                            .button("抓取全部")
                            .icon(IconName::Download)
                            .icon_only()
                            .ghost()
                            .tooltip("抓取全部仓库")
                            .disabled(running)
                            .clicked()
                        {
                            self.start_batch(self.targets(false), true);
                        }
                        if ui
                            .button(format_args!("同步全部  {}", self.repos.len()))
                            .icon(IconName::Sync)
                            .primary()
                            .disabled(running)
                            .clicked()
                        {
                            self.start_batch(self.targets(false), false);
                        }
                    }
                });
            ui.separator();
            if self.repos.is_empty() {
                ui.column().fill().center().gap(16).children(|ui| {
                    ui.image(&self.logo).size(80, 80);
                    ui.title("SourceNeo");
                    ui.text("将本地 Git 仓库拖到这里，或从下方选择").muted();
                    ui.row().gap(10).children(|ui| {
                        for (mode, label, name) in [
                            (0, "添加仓库", IconName::FolderPlus),
                            (1, "扫描目录", IconName::Search),
                            (2, "克隆仓库", IconName::Download),
                        ] {
                            if ui
                                .button(label)
                                .icon(name)
                                .when(mode == 0, |b| b.primary())
                                .clicked()
                            {
                                self.open(Dialog::acquire(mode));
                            }
                        }
                    });
                });
            } else if self.viewer.as_ref().is_some_and(|v| v.full) {
                self.viewer_ui(ui);
            } else {
                let stacked = self.prefs.stacked || width < 820.;
                // At minimum window size the stacked sidebar would leave only a
                // single line of code. Bring it back when the preview closes.
                if stacked && self.viewer.is_some() && height - self.prefs.stack_height < 520. {
                    self.content(ui);
                } else {
                    let mut extent = if stacked {
                        self.prefs.stack_height
                    } else {
                        self.prefs.sidebar
                    };
                    ui.key(stacked, |ui| {
                        let split = ui.resizable(&mut extent);
                        let split = if stacked {
                            split
                                .vertical()
                                .min(124)
                                .max((height - 360.).max(124.))
                                .min_rest(300)
                        } else {
                            split.min(260).max(560).min_rest(560)
                        };
                        split
                            .first(|ui| self.repo_panel(ui, stacked))
                            .second(|ui| self.content(ui));
                    });
                    if stacked {
                        self.prefs.stack_height = extent;
                    } else {
                        self.prefs.sidebar = extent;
                    }
                }
            }
            ui.separator();
            ui.row()
                .w_fill()
                .h(22)
                .px(9)
                .gap(8)
                .bg(t.muted)
                .children(|ui| {
                    if !self.refreshing.is_empty() {
                        ui.spinner().size(11);
                        ui.text("刷新中").text_size(11).muted();
                    } else if !self.busy.is_empty() {
                        ui.spinner().size(11);
                        ui.text(format_args!("正在处理 {} 个仓库", self.busy.len()))
                            .text_size(11)
                            .muted();
                    } else {
                        ui.icon(IconName::Check).size(13).text_color(t.success);
                        ui.text("就绪").text_size(11).muted();
                    }
                    ui.vertical_separator();
                    truncated(ui, &self.selected, Font::mono(11.), t.muted_foreground);
                    if let Some(secs) = self
                        .statuses
                        .get(&self.selected)
                        .and_then(|s| s.last_fetched)
                    {
                        ui.text(format!("上次抓取 {}", clock(secs, true)))
                            .text_size(11)
                            .muted();
                    }
                    ui.text(concat!("v", env!("CARGO_PKG_VERSION")))
                        .mono()
                        .muted()
                        .text_size(11);
                });
        });
    }

    fn content(&mut self, ui: &mut Ui<'_>) {
        let Some(repo) = self.selected_repo().cloned() else {
            return;
        };
        let t = ui.theme();
        let busy = self.operation_pending(&repo.path);
        let width = ui.available_width();
        let branch = self
            .statuses
            .get(&repo.path)
            .map(|s| s.branch.clone())
            .unwrap_or_else(|| "切换分支".into());
        ui.row().w_fill().h(32).px(10).gap(5).children(|ui| {
            ui.icon(IconName::FolderOpen).size(17).text_color(t.accent);
            truncated(
                ui,
                &repo.name,
                Font::ui(13.).weight(cpui::FontWeight::SEMIBOLD),
                t.foreground,
            );
            // CPUI buttons don't truncate their label. Leave room for both
            // icons, the gaps between them and the button's horizontal padding.
            let branch_width = (width * 0.24).min(218.);
            let adornments = 2. * (t.font_size + 2.) + 5. * t.spacing;
            let label = fit_text(&branch, branch_width - adornments, |s| {
                ui.font_system().measure(Font::ui(t.font_size), s)
            });
            if ui
                .button(&label)
                .aria_label(&branch)
                .aria_description("切换或管理分支")
                .icon(IconName::GitBranch)
                .icon_end(IconName::ChevronDown)
                .ghost()
                .w(branch_width)
                .when(label != branch, |b| b.tooltip(&branch))
                .disabled(busy)
                .clicked()
            {
                self.branches(&repo);
            }
            if width > 680. {
                if icon(ui, IconName::Terminal, "在终端打开") {
                    self.tool(repo.path.clone(), "terminal");
                }
                if icon(ui, IconName::Code, "在编辑器打开") {
                    self.tool(repo.path.clone(), "editor");
                }
                ui.vertical_separator();
            }
            if ui
                .button("抓取")
                .icon(IconName::Download)
                .ghost()
                .disabled(busy)
                .clicked()
            {
                self.fetch(&repo);
            }
            if ui
                .button("预览")
                .icon(IconName::Eye)
                .ghost()
                .disabled(busy)
                .aria_description("预览同步计划，不联网")
                .clicked()
            {
                self.sync_preview(&repo);
            }
            if ui
                .button("同步")
                .icon(if repo.sync_disabled {
                    IconName::Lock
                } else {
                    IconName::Sync
                })
                .outline()
                .disabled(busy || repo.sync_disabled)
                .clicked()
            {
                self.remote(repo.path.clone(), false, None, false);
            }
            let menu = ui
                .button("更多")
                .icon_only()
                .icon(IconName::More)
                .ghost()
                .tooltip("仓库操作")
                .response();
            ui.dropdown_menu(&menu)
                .align(cpui::Align::End)
                .children(|ui| self.repo_menu(ui, &repo));
        });
        let mut details = false;
        if let Some(status) = self.statuses.get(&self.selected) {
            let fg = status_color(t, status);
            let (text_clicked, bar) = ui
                .row()
                .w_fill()
                .h(30)
                .px(10)
                .gap(9)
                .bg(t.background.mix(fg, 0.075))
                .children_with_response(|ui| {
                    ui.icon(if status.kind == StatusKind::Synced {
                        IconName::Check
                    } else {
                        IconName::Info
                    })
                    .size(15)
                    .text_color(fg);
                    let mut clicked = truncated(ui, &status.message, Font::ui(12.), fg).clicked();
                    if repo.sync_disabled {
                        chip(ui, "禁止同步", t.warning);
                    }
                    if let Some(upstream) = &status.upstream {
                        if width > 650. {
                            clicked |= truncated_width(
                                ui,
                                upstream,
                                Font::mono(11.),
                                t.muted_foreground,
                                132,
                            )
                            .clicked();
                        }
                    }
                    ui.icon(IconName::ChevronRight).size(12).text_color(fg);
                    clicked
                });
            details = bar.clicked() || text_clicked;
        } else if let Some(e) = self.failures.get(&self.selected) {
            let (message, bar) = ui
                .row()
                .w_fill()
                .h(30)
                .px(10)
                .bg(t.background.mix(t.danger, 0.07))
                .children_with_response(|ui| truncated(ui, e, Font::ui(12.), t.danger));
            details = bar.clicked() || message.clicked();
        }
        if details {
            self.open(Dialog::Status(repo.clone()));
        }
        let mut tab = self.tab;
        let changed = self.statuses.get(&self.selected).map_or(0, |s| s.changed);
        let label = |name: &str, count| {
            if count > 0 {
                format!("{name} {count}")
            } else {
                name.to_string()
            }
        };
        let (worktrees, stashes) = self.tab_counts.unwrap_or_default();
        ui.row().w_fill().h(32).px(8).children(|ui| {
            ui.tabs(
                &mut tab,
                &[
                    (Tab::History, "提交历史"),
                    (Tab::Changes, &label("改动", changed)),
                    (Tab::Compare, "上游比较"),
                    (Tab::Worktrees, &label("Worktree", worktrees)),
                    (Tab::Stash, &label("Stash", stashes)),
                    (Tab::Logs, "操作日志"),
                ],
            )
            .line();
            ui.spacer();
            if icon(ui, IconName::Refresh, "刷新当前视图") {
                self.load_tab();
            }
        });
        ui.separator();
        if self.tab != tab {
            self.show_tab(tab);
        }
        if self.lists.loading {
            waiting(ui, "正在读取…");
            return;
        }
        if let Some(error) = &self.lists.error {
            let mut retry = false;
            ui.column().fill().p(18).gap(12).center().children(|ui| {
                ui.text(error).text_color(t.danger).selectable();
                retry = ui.button("重新加载").clicked();
            });
            if retry {
                self.load_tab();
            }
            return;
        }
        if self.viewer.is_some() && self.tab != Tab::Changes {
            let mut size = self.prefs.diff_height;
            ui.resizable(&mut size)
                .vertical()
                .size_second()
                .min(210)
                .min_rest(120)
                .first(|ui| self.tab_body(ui))
                .second(|ui| self.viewer_ui(ui));
            self.prefs.diff_height = size;
        } else {
            self.tab_body(ui);
        }
    }

    fn tab_body(&mut self, ui: &mut Ui<'_>) {
        ui.key(self.tab, |ui| match self.tab {
            Tab::History => self.history_ui(ui),
            Tab::Changes => self.viewer_ui(ui),
            Tab::Compare => self.compare_ui(ui),
            Tab::Worktrees => self.worktrees(ui),
            Tab::Stash => self.stashes(ui),
            Tab::Logs => self.logs(ui),
        });
    }

    pub fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.viewer = None;
        self.lists = Lists::default();
        self.tab_id = self.serial();
        if tab == Tab::History && self.feed.cached() && self.feed.all == self.prefs.all_branches {
            self.feed.restore = true;
        } else {
            self.load_tab();
        }
    }

    pub fn load_tab_counts(&mut self) {
        let path = self.selected.clone();
        self.jobs.read_latest(
            &mut self.counts_request,
            move |s| s.repo_tab_counts(&path),
            // The tabs surface their own errors when opened. Only show verified counts.
            |app, counts| app.tab_counts = counts.ok(),
        );
    }

    pub fn load_tab(&mut self) {
        self.viewer = None;
        self.lists.error = None;
        self.lists.loading = false;
        let id = self.serial();
        self.tab_id = id;
        let path = self.selected.clone();
        let tab = self.tab;
        match tab {
            Tab::History => self.history_request(false, true),
            Tab::Changes => self.inspect(Source::Working),
            _ => {
                self.lists.loading = true;
                self.jobs.run(
                    move |s| {
                        let mut items = Lists::default();
                        match tab {
                            Tab::Compare => items.comparison = Some(s.compare(&path)?),
                            Tab::Worktrees => items.worktrees = s.repo_worktrees(&path)?,
                            Tab::Stash => items.stashes = s.repo_stashes(&path)?,
                            Tab::Logs => items.logs = s.logs(),
                            _ => unreachable!(),
                        }
                        Ok(items)
                    },
                    move |app, res| {
                        if app.tab_id != id {
                            return;
                        }
                        app.lists.loading = false;
                        match res {
                            Err(e) => app.lists.error = Some(e.message),
                            Ok(mut items) => {
                                if let Some((worktrees, stashes)) = &mut app.tab_counts {
                                    match tab {
                                        Tab::Worktrees => *worktrees = items.worktrees.len(),
                                        Tab::Stash => *stashes = items.stashes.len(),
                                        _ => {}
                                    }
                                }
                                items.log_search = std::mem::take(&mut app.lists.log_search);
                                items.log_filter = app.lists.log_filter;
                                items.all_logs = app.lists.all_logs;
                                app.lists = items;
                                if let Some(c) = &app.lists.comparison {
                                    app.inspect(Source::Compare {
                                        head: c.head.clone(),
                                        target: c.target.clone(),
                                    });
                                }
                            }
                        }
                    },
                );
            }
        }
    }

    fn compare_ui(&mut self, ui: &mut Ui<'_>) {
        let Some(c) = &self.lists.comparison else {
            return;
        };
        let t = ui.theme();
        let mut selected = None;
        ui.row().w_fill().h(32).px(10).gap(6).children(|ui| {
            ui.icon(IconName::Compare).size(15);
            let title = format!(
                "{}   {}  →  HEAD   {}",
                c.upstream,
                short(&c.target),
                short(&c.head)
            );
            truncated(ui, &title, Font::mono(12.), t.foreground);
            if ui
                .button(format!("文件差异  {}", c.files.len()))
                .small()
                .clicked()
            {
                selected = Some(Source::Compare {
                    head: c.head.clone(),
                    target: c.target.clone(),
                });
            }
        });
        ui.row().fill().gap(6).px(10).children(|ui| {
            for (title, history) in [("本地独有", &c.local), ("上游独有", &c.remote)] {
                ui.column().fill().gap(4).children(|ui| {
                    ui.text(format_args!(
                        "{title}   {}{}",
                        history.commits.len(),
                        if history.has_more {
                            "+（仅显示前 100 条）"
                        } else {
                            ""
                        }
                    ))
                    .text_size(12)
                    .muted();
                    if history.commits.is_empty() {
                        empty(ui, IconName::Check, "没有独有提交");
                        return;
                    }
                    ui.list(history.commits.len())
                        .fill()
                        .row_height(32)
                        .show(|ui, i| {
                            let commit = &history.commits[i];
                            let (subject, row) = ui
                                .row()
                                .fill()
                                .px(6)
                                .gap(9)
                                .hover(|s| s.bg(t.muted))
                                .children_with_response(|ui| {
                                    ui.text(short(&commit.hash)).mono().text_size(11).muted();
                                    truncated(ui, &commit.subject, Font::ui(12.), t.foreground)
                                });
                            if row.clicked() || subject.clicked() {
                                selected = Some(Source::Commit(commit.clone()));
                            }
                        });
                });
            }
        });
        if let Some(source) = selected {
            self.inspect(source);
        }
    }

    fn worktrees(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let mut remove = None;
        let mut open = None;
        ui.list(self.lists.worktrees.len())
            .fill()
            .row_height(60)
            .show(|ui, i| {
                let tree = &self.lists.worktrees[i];
                ui.row()
                    .fill()
                    .px(10)
                    .gap(6)
                    .hover(|s| s.bg(t.muted))
                    .children(|ui| {
                        ui.icon(IconName::Worktree).size(17).text_color(t.accent);
                        ui.column().w_fill().gap(2).children(|ui| {
                            ui.row().w_fill().gap(5).children(|ui| {
                                let branch = tree.branch.as_deref().unwrap_or(if tree.bare {
                                    "裸仓库"
                                } else {
                                    "游离 HEAD"
                                });
                                truncated(
                                    ui,
                                    branch,
                                    Font::ui(12.).weight(cpui::FontWeight::SEMIBOLD),
                                    t.foreground,
                                );
                                if tree.main {
                                    chip(ui, "主工作树", t.accent);
                                }
                                if tree.current {
                                    chip(ui, "当前", t.success);
                                }
                                if tree.locked {
                                    chip(ui, "已锁定", t.warning);
                                }
                                if tree.prunable {
                                    chip(ui, "可清理", t.warning);
                                }
                                ui.text(short(&tree.head)).mono().text_size(11).muted();
                            });
                            truncated(ui, &tree.path, Font::mono(12.), t.muted_foreground);
                            if let Some(reason) =
                                tree.lock_reason.as_ref().or(tree.prune_reason.as_ref())
                            {
                                truncated(ui, reason, Font::ui(11.), t.warning);
                            }
                        });
                        if !tree.prunable && !tree.bare {
                            if icon(ui, IconName::Terminal, "在终端打开") {
                                self.tool(tree.path.clone(), "terminal");
                            }
                            if icon(ui, IconName::Code, "在编辑器打开") {
                                self.tool(tree.path.clone(), "editor");
                            }
                            if !tree.current && icon(ui, IconName::FolderOpen, "打开工作树") {
                                open = Some(tree.path.clone());
                            }
                        }
                        if icon(ui, IconName::Copy, "复制路径") {
                            ui.copy_text(&tree.path);
                        }
                        if ui
                            .button("删除工作树")
                            .icon_only()
                            .icon(IconName::Trash)
                            .ghost()
                            .tooltip("删除工作树")
                            .disabled(
                                tree.main
                                    || tree.current
                                    || tree.bare
                                    || self.operation_pending(&self.selected)
                                    || self.operation_pending(&tree.path),
                            )
                            .clicked()
                        {
                            remove = Some(tree.clone());
                        }
                    });
            });
        if let Some(path) = open {
            self.import(vec![path]);
        }
        if let Some(tree) = remove {
            self.confirm(Confirm::Worktree(self.selected.clone(), tree, false));
        }
    }

    fn stashes(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        if self.lists.stashes.is_empty() {
            empty(ui, IconName::Archive, "这个仓库还没有 Stash");
            return;
        }
        let mut selected = None;
        let mut remove = None;
        ui.list(self.lists.stashes.len())
            .fill()
            .row_height(34)
            .show(|ui, i| {
                let entry = &self.lists.stashes[i];
                let active =
                    self.viewer.as_ref().and_then(|v| v.source.hash()) == Some(entry.hash.as_str());
                let (text_clicked, line) = ui
                    .row()
                    .fill()
                    .px(8)
                    .gap(8)
                    .bg(if active {
                        t.background.mix(t.accent, 0.12)
                    } else {
                        t.background
                    })
                    .hover(|s| s.bg(t.muted))
                    .children_with_response(|ui| {
                        ui.icon(IconName::Archive).text_color(t.accent).size(14);
                        ui.text(&entry.reference)
                            .mono()
                            .text_size(11)
                            .text_color(t.accent);
                        let (message, branch) =
                            stash_columns(&entry.branch, &entry.message, ui.available_width());
                        let mut clicked =
                            truncated(ui, &message, Font::ui(12.), t.foreground).clicked();
                        if let Some(branch) = branch {
                            clicked |=
                                truncated_width(ui, branch, Font::ui(11.), t.muted_foreground, 98)
                                    .clicked();
                        }
                        ui.text(short(&entry.hash)).mono().text_size(11).muted();
                        ui.text(time(&entry.date)).text_size(11).muted();
                        if ui
                            .button("删除 Stash")
                            .icon(IconName::Trash)
                            .icon_only()
                            .tooltip("删除 Stash")
                            .ghost()
                            .disabled(self.operation_pending(&self.selected))
                            .clicked()
                        {
                            remove = Some(entry.clone());
                        }
                        clicked
                    });
                if line.clicked() || text_clicked {
                    selected = Some(entry.clone());
                }
            });
        if let Some(entry) = selected {
            self.inspect(Source::Stash(entry));
        }
        if let Some(entry) = remove {
            self.confirm(Confirm::Stash(self.selected.clone(), entry));
        }
    }

    fn logs(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let lists = &mut self.lists;
        ui.row().w_fill().h(36).px(10).gap(6).children(|ui| {
            ui.text_input(&mut lists.log_search)
                .placeholder("搜索最近 500 条日志")
                .icon(IconName::Search)
                .w_fill()
                .clearable();
            ui.select(
                &mut lists.log_filter,
                &[
                    (0, "全部级别"),
                    (1, "成功"),
                    (2, "提示"),
                    (3, "警告"),
                    (4, "错误"),
                ],
            )
            .w(96);
            ui.checkbox(&mut lists.all_logs, "所有仓库");
            if icon(ui, IconName::Download, "导出筛选结果为 JSON") {
                ui.show_file_dialog(
                    "export",
                    FileDialog::save_file()
                        .file_name("SourceNeo.json")
                        .filter("JSON", &["json"]),
                );
            }
        });
        let key = lists.log_search.trim().to_lowercase();
        let repo = sourceneo_lib::git::redact(&self.selected);
        let logs: Vec<_> = lists
            .logs
            .iter()
            .filter(|l| {
                (lists.all_logs || l.path == repo)
                    && (lists.log_filter == 0
                        || l.level
                            == ["", "success", "info", "warning", "error"]
                                [lists.log_filter as usize])
                    && (key.is_empty()
                        || l.message.to_lowercase().contains(&key)
                        || l.path.to_lowercase().contains(&key))
            })
            .collect();
        if logs.is_empty() {
            empty(ui, IconName::List, "没有匹配的日志");
        } else {
            ui.list(logs.len())
                .fill()
                .estimated_row_height(44)
                .show(|ui, i| {
                    let l = logs[i];
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(5)
                        .gap(8)
                        .hover(|s| s.bg(t.muted))
                        .children(|ui| {
                            let (label, color) = match l.level.as_str() {
                                "error" => ("错误", t.danger),
                                "warning" => ("警告", t.warning),
                                "success" => ("成功", t.success),
                                _ => ("提示", t.accent),
                            };
                            chip(ui, label, color);
                            ui.column().w_fill().gap(2).children(|ui| {
                                let phase = l.stage.as_deref().map(stage).unwrap_or("");
                                let span = l
                                    .elapsed_ms
                                    .map(|v| format!(" · {:.1} 秒", v as f32 / 1000.))
                                    .unwrap_or_default();
                                let name = if lists.all_logs { l.path.as_str() } else { "" };
                                let info =
                                    format!("{}   {name}  {phase}{span}", clock(l.time, true));
                                truncated(ui, &info, Font::ui(11.), t.muted_foreground);
                                ui.text(&l.message).w_fill().selectable();
                            });
                            if icon(ui, IconName::Copy, "复制日志") {
                                ui.copy_text(&l.message);
                            }
                        });
                });
        }
        if let Some(path) = ui
            .file_dialog_result("export")
            .and_then(|p| p.first())
            .cloned()
        {
            let data: Vec<_> = logs.into_iter().cloned().collect();
            self.writing += 1;
            self.jobs.run(
                move |_| save(&path, &data).map_err(|e| GitError::new("io", e.to_string())),
                |app, r| {
                    app.writing -= 1;
                    match r {
                        Ok(()) => app.notice("操作日志已导出"),
                        Err(e) => app.error(e),
                    }
                },
            );
        }
    }
}

#[test]
fn stash_keeps_the_branch_in_a_narrow_panel() {
    let (message, branch) = stash_columns("feat-a", "临时保存", 690.);
    assert_eq!(message, "feat-a · 临时保存");
    assert_eq!(branch, None);
    let (message, branch) = stash_columns("feat-a", "临时保存", 760.);
    assert_eq!(message, "临时保存");
    assert_eq!(branch, Some("feat-a"));
    let (message, branch) = stash_columns("", "临时保存", 560.);
    assert_eq!(message, "临时保存");
    assert_eq!(branch, None);
}
