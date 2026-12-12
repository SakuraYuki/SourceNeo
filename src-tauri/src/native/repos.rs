use super::*;
use dialogs::Confirm;

const ROW_HEIGHT: f32 = 30.;

#[derive(Debug, Hash, PartialEq, Eq, Clone)]
pub enum Group {
    Pinned,
    Custom(String),
    Other,
}

impl Group {
    fn name(&self) -> &str {
        match self {
            Self::Pinned => "置顶",
            Self::Other => "未分组",
            Self::Custom(name) => name,
        }
    }

    fn target(&self) -> Option<String> {
        if let Self::Custom(name) = self {
            Some(name.to_owned())
        } else {
            None
        }
    }
}

#[derive(Default, Debug, Copy, Clone, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Attention,
    Changes,
}

enum Entry {
    Heading(Group, Vec<usize>),
    Repo(Group, usize),
}

fn check(ui: &mut Ui<'_>, yes: bool, partial: bool, label: &str, disabled: bool) -> bool {
    let mut value = yes;
    ui.checkbox(&mut value, "")
        .aria_label(label)
        .indeterminate(partial)
        .disabled(disabled)
        .changed()
}

fn draw_repo(
    p: &mut Painter<'_>,
    (repo, display): (&Repo, &str),
    stat: Option<&RepoStatus>,
    selected: bool,
    linked: bool,
    (label, fg): (&str, Color),
    pointer: Option<(f32, f32)>,
) -> Option<String> {
    let t = *p.theme();
    let (w, h) = p.size();
    let row = p.response();
    let hover_x = pointer
        .filter(|_| row.hovered())
        .map(|(x, _)| x - row.rect().x);
    let mut hidden = Vec::new();
    let hidden_changes;
    let mut hidden_branch = None;
    let title = Font::ui(13.).weight(cpui::FontWeight(530));
    let small = Font::ui(11.5);
    let muted = t.muted_foreground;
    let center = h / 2.;
    let ink = if selected { t.accent } else { t.foreground };
    let flags = [
        (repo.pinned, IconName::Pin),
        (repo.sync_disabled, IconName::Lock),
        (linked, IconName::Worktree),
    ];
    let markers = flags.iter().filter(|(show, _)| *show).count() as f32 * 15.;

    // Keep the status at the right edge. Share what's left between
    // the name and branch, lending unused space to a long name.
    let status = fit(p, small, label, w * 0.40);
    let x = w - p.measure(small, &status);
    let over_status = hover_x.is_some_and(|px| px >= x - 9.);
    if over_status && status != label {
        hidden.push(label);
    }
    p.rounded(Rect::new(x - 9., center - 2.5, 5., 5.), 2.5, fg);
    p.text(small, (x, center - 8.), status, fg);
    let mut right = x - 17.;
    if let Some(s) = stat {
        if s.changed > 0 && s.kind != StatusKind::Attention {
            let changes = format!("{} M", s.changed);
            let width = p.measure(small, &changes);
            if right - width - markers >= 86. {
                right -= width;
                p.text(small, (right, center - 8.), changes, t.warning);
                right -= 7.;
            } else if over_status {
                hidden_changes = format!("{} 项改动", s.changed);
                hidden.push(&hidden_changes);
            }
        }
        let space = right - 20. - markers;
        let show_icon = space >= 130.;
        let gap = if show_icon { 22. } else { 6. };
        let name_width = p.measure(title, display).min((space * 0.58).max(46.));
        let limit = (space - name_width - gap).min(if w > 500. { 220. } else { 96. });
        if !s.branch.is_empty() && limit >= 25. {
            let branch = fit(p, small, &s.branch, limit);
            let end = right;
            right -= p.measure(small, &branch);
            if branch != s.branch && hover_x.is_some_and(|px| (right..end).contains(&px)) {
                hidden.push(&s.branch);
            }
            p.text(small, (right, center - 8.), branch, muted);
            if show_icon {
                p.icon(
                    IconName::GitBranch,
                    Rect::new(right - 15., center - 6., 12., 12.),
                    muted,
                );
            }
            right -= gap;
        } else if !s.branch.is_empty() {
            hidden_branch = Some(s.branch.as_str());
        }
    }
    p.icon(
        if selected {
            IconName::FolderOpen
        } else {
            IconName::Folder
        },
        Rect::new(0., center - 7.5, 15., 15.),
        if selected { t.accent } else { muted },
    );
    let name = fit(p, title, display, right - 20. - markers);
    let mut x = 20. + p.measure(title, &name);
    if hover_x.is_some_and(|px| px < x) {
        if name != display {
            hidden.push(if display == repo.name {
                display
            } else {
                &repo.path
            });
        }
        if let Some(branch) = hidden_branch {
            hidden.push(branch);
        }
    }
    p.text(title, (20., center - 9.), name, ink);
    for (show, glyph) in flags {
        if show {
            p.icon(
                glyph,
                Rect::new(x + 3., center - 6., 12., 12.),
                if glyph == IconName::Lock {
                    t.warning
                } else {
                    muted
                },
            );
            x += 15.;
        }
    }
    (!hidden.is_empty()).then(|| hidden.join("\n"))
}

impl Desktop {
    pub fn select_repo(&mut self, path: String) {
        if self.selected == path {
            return;
        }
        if self.feed.cached() && self.repos.iter().any(|r| r.path == self.selected) {
            self.feeds
                .push_front((self.selected.clone(), std::mem::take(&mut self.feed)));
            self.feeds.truncate(12);
        }
        self.selected = path;
        self.tab_counts = None;
        self.counts_request = Arc::default();
        self.viewer = None;
        self.lists = Lists::default();
        self.tab_id = self.serial();
        let cached = self
            .feeds
            .iter()
            .position(|(p, feed)| *p == self.selected && feed.all == self.prefs.all_branches);
        self.feed = cached
            .and_then(|i| self.feeds.remove(i))
            .map(|(_, feed)| feed)
            .unwrap_or_default();
        self.feed.restore = true;
        if self.selected.is_empty() {
            return;
        }
        self.queue_status(&self.selected.clone());
        if self.tab != Tab::History || !self.feed.cached() {
            self.load_tab();
        }
        self.load_tab_counts();
    }

    pub fn update_repos(&mut self, selected: Option<String>) {
        self.repos = self.service.list();
        self.groups = self.service.groups();
        let paths: HashSet<_> = self.repos.iter().map(|r| r.path.as_str()).collect();
        self.checked.retain(|p| paths.contains(p.as_str()));
        self.statuses.retain(|p, _| paths.contains(p.as_str()));
        self.failures.retain(|p, _| paths.contains(p.as_str()));
        self.schedule.retain(|p, _| paths.contains(p.as_str()));
        self.feeds.retain(|(p, _)| paths.contains(p.as_str()));
        let path = selected
            .filter(|p| paths.contains(p.as_str()))
            .unwrap_or_else(|| {
                if paths.contains(self.selected.as_str()) {
                    self.selected.clone()
                } else {
                    self.repos
                        .first()
                        .map(|r| r.path.clone())
                        .unwrap_or_default()
                }
            });
        self.select_repo(path);
        self.refresh(false);
    }

    pub fn import(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        self.writing += 1;
        let modal = self.modal.id;
        self.modal.pending = self.modal.id != 0;
        self.jobs.run(
            move |s| {
                let mut added = vec![];
                let mut failed = vec![];
                for path in paths {
                    match s.add(&path) {
                        Ok(repo) => added.push(repo.path),
                        Err(e) => failed.push(format!("{path}  ·  {e}")),
                    }
                }
                Ok((added, failed))
            },
            move |app, r| {
                app.writing -= 1;
                let (added, failed) = r.unwrap();
                if !added.is_empty() {
                    app.search.clear();
                    app.filter = Filter::All;
                    app.update_repos(added.first().cloned());
                }
                if app.modal.id == modal && app.modal.open() {
                    app.modal.pending = false;
                    if failed.is_empty() {
                        app.modal.close();
                    } else {
                        if let Some(Dialog::Acquire(a)) = &mut app.modal.dialog {
                            for path in &added {
                                a.selected.remove(path);
                            }
                        }
                        app.modal.error = failed.join("\n");
                    }
                } else if !failed.is_empty() {
                    app.error(failed.join("\n"));
                }
                if failed.is_empty() {
                    app.notice(format!("已打开 {} 个仓库", added.len()));
                }
            },
        );
    }

    pub fn edit_group(&mut self, edit: GroupEdit) {
        self.writing += 1;
        let id = self.modal.id;
        self.modal.pending = self.modal.id != 0;
        self.jobs.run(
            move |s| s.edit_groups(edit),
            move |app, result| {
                app.writing -= 1;
                if app.modal.id == id {
                    app.modal.pending = false;
                }
                match result {
                    Ok(_) => {
                        app.groups = app.service.groups();
                        if app.modal.id != id {
                            return;
                        }
                        if let Some(Dialog::Groups { name, old }) = &mut app.modal.dialog {
                            name.clear();
                            *old = None;
                            app.modal.error.clear();
                        }
                    }
                    Err(e) => app.modal_error(id, e),
                }
            },
        );
    }

    fn flags(&mut self, repo: &Repo, pin: bool) {
        let path = repo.path.clone();
        if !self.busy.insert(path.clone()) {
            return;
        }
        let patch = RepoFlagsPatch {
            pinned: pin.then_some(!repo.pinned),
            sync_disabled: (!pin).then_some(!repo.sync_disabled),
        };
        let key = path.clone();
        self.jobs.run(
            move |s| s.update_repo_flags(&key, patch),
            move |app, r| {
                app.busy.remove(&path);
                match r {
                    Ok(new) => {
                        if let Some(repo) = app.repos.iter_mut().find(|r| r.path == new.path) {
                            *repo = new;
                        }
                    }
                    Err(e) => app.error(e),
                }
            },
        );
    }

    pub fn tool(&self, path: String, kind: &'static str) {
        self.jobs.run(
            move |s| s.open_tool(&path, kind),
            |app, r| {
                if let Err(e) = r {
                    app.error(e);
                }
            },
        );
    }

    pub fn diagnostic(&self, path: String) {
        self.jobs.run(
            move |s| s.diagnostic(&path),
            |app, r| match r {
                Ok(text) => app.clipboard = Some(text),
                Err(e) => app.error(e),
            },
        );
    }

    fn move_paths(&self, repo: &Repo) -> Vec<String> {
        if self.checked.contains(&repo.path) {
            self.checked.iter().cloned().collect()
        } else {
            vec![repo.path.clone()]
        }
    }

    pub fn repo_menu(&mut self, ui: &mut Ui<'_>, repo: &Repo) {
        let busy = self.operation_pending(&repo.path);
        if ui
            .menu_item("抓取远端")
            .icon(IconName::Download)
            .disabled(busy)
            .clicked()
        {
            self.fetch(repo);
        }
        if ui
            .menu_item("同步预览")
            .icon(IconName::Eye)
            .disabled(busy)
            .clicked()
        {
            self.sync_preview(repo);
        }
        if ui
            .menu_item("同步仓库")
            .icon(IconName::Sync)
            .disabled(busy || repo.sync_disabled)
            .clicked()
        {
            self.remote(repo.path.clone(), false, None, false);
        }
        ui.menu_separator();
        if ui
            .menu_item("切换分支")
            .icon(IconName::GitBranch)
            .disabled(busy)
            .clicked()
        {
            self.branches(repo);
        }
        if ui.menu_item("搜索提交").icon(IconName::Search).clicked() {
            self.select_repo(repo.path.clone());
            self.search_history();
        }
        if ui.menu_item("与上游比较").icon(IconName::Compare).clicked() {
            self.select_repo(repo.path.clone());
            self.show_tab(Tab::Compare);
        }
        if ui.menu_item("打开终端").icon(IconName::Terminal).clicked() {
            self.tool(repo.path.clone(), "terminal");
        }
        if ui.menu_item("打开编辑器").icon(IconName::Code).clicked() {
            self.tool(repo.path.clone(), "editor");
        }
        if ui.menu_item("复制路径").icon(IconName::Copy).clicked() {
            ui.copy_text(&repo.path);
        }
        if ui
            .menu_item("复制诊断信息")
            .icon(IconName::Clipboard)
            .clicked()
        {
            self.diagnostic(repo.path.clone());
        }
        ui.menu_separator();
        if ui
            .menu_item(if repo.pinned {
                "取消置顶"
            } else {
                "置顶仓库"
            })
            .icon(IconName::Pin)
            .disabled(busy)
            .clicked()
        {
            self.flags(repo, true);
        }
        if ui
            .menu_item(if repo.sync_disabled {
                "允许同步"
            } else {
                "禁止同步"
            })
            .icon(if repo.sync_disabled {
                IconName::Unlock
            } else {
                IconName::Lock
            })
            .disabled(busy)
            .clicked()
        {
            self.flags(repo, false);
        }
        let paths = self.move_paths(repo);
        ui.submenu(format!("移动到分组 · {}", paths.len()))
            .icon(IconName::Folders)
            .children(|ui| self.move_menu(ui, &paths));
        if ui
            .menu_item("从列表移除")
            .icon(IconName::Trash)
            .danger()
            .disabled(busy)
            .clicked()
        {
            self.confirm(Confirm::RemoveRepo(repo.clone()));
        }
    }

    fn move_menu(&mut self, ui: &mut Ui<'_>, paths: &[String]) {
        for i in 0..self.groups.len() {
            let name = &self.groups[i].name;
            if ui.menu_item(name).clicked() {
                self.edit_group(GroupEdit::Move {
                    paths: paths.to_vec(),
                    group: Some(name.clone()),
                });
            }
        }
        if ui.menu_item("未分组").clicked() {
            self.edit_group(GroupEdit::Move {
                paths: paths.to_vec(),
                group: None,
            });
        }
        ui.menu_separator();
        if ui.menu_item("管理分组…").clicked() {
            self.open(Dialog::groups());
        }
    }

    fn entries(&self) -> Vec<Entry> {
        let query = self.search.trim().to_lowercase();
        let visible: Vec<_> = self
            .repos
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let status = self.statuses.get(&r.path);
                let matches = match self.filter {
                    Filter::All => true,
                    Filter::Attention => {
                        self.failures.contains_key(&r.path)
                            || status.is_some_and(|s| s.kind != StatusKind::Synced)
                    }
                    Filter::Changes => status.is_some_and(|s| s.changed > 0),
                };
                matches
                    && (query.is_empty()
                        || r.path.to_lowercase().contains(&query)
                        || r.name.to_lowercase().contains(&query)
                        || status.is_some_and(|s| s.branch.to_lowercase().contains(&query)))
            })
            .map(|(i, _)| i)
            .collect();
        let membership: HashMap<_, _> = self
            .groups
            .iter()
            .flat_map(|g| g.paths.iter().map(|p| (p, g.name.as_str())))
            .collect();
        let grouped = !self.groups.is_empty() || self.repos.iter().any(|r| r.pinned);
        let mut entries = Vec::new();
        for group in std::iter::once(Group::Pinned)
            .chain(self.groups.iter().map(|g| Group::Custom(g.name.clone())))
            .chain(std::iter::once(Group::Other))
        {
            let mut indexes: Vec<_> = visible
                .iter()
                .copied()
                .filter(|&i| {
                    let r = &self.repos[i];
                    match &group {
                        Group::Pinned => r.pinned,
                        Group::Custom(name) => membership.get(&r.path) == Some(&name.as_str()),
                        Group::Other => !membership.contains_key(&r.path),
                    }
                })
                .collect();
            if indexes.is_empty()
                && (group == Group::Pinned || !query.is_empty() || self.filter != Filter::All)
            {
                continue;
            }
            indexes.sort_by_key(|&i| !self.repos[i].pinned);
            if grouped {
                entries.push(Entry::Heading(group.clone(), indexes.clone()));
            }
            if !grouped || !self.collapsed.contains(&group) {
                entries.extend(indexes.into_iter().map(|i| Entry::Repo(group.clone(), i)));
            }
        }
        entries
    }

    fn toggle(&mut self, rows: &[Entry], at: usize, shift: bool) {
        let Entry::Repo(group, index) = &rows[at] else {
            return;
        };
        let path = &self.repos[*index].path;
        let remove = self.checked.contains(path);
        let anchor = self.anchor.as_ref().and_then(|(g, p)| {
            rows.iter().position(
                |r| matches!(r,Entry::Repo(section,i) if section==g && self.repos[*i].path==*p),
            )
        });
        let start = if shift { anchor.unwrap_or(at) } else { at };
        if !shift || anchor.is_none() {
            self.anchor = Some((group.clone(), path.clone()));
        }
        for entry in &rows[at.min(start)..=at.max(start)] {
            if let Entry::Repo(_, i) = entry {
                let key = &self.repos[*i].path;
                if remove {
                    self.checked.remove(key);
                } else {
                    self.checked.insert(key.clone());
                }
            }
        }
    }

    fn group_check(&mut self, ui: &mut Ui<'_>, ids: &[usize], title: &str) {
        let n = ids
            .iter()
            .filter(|&&i| self.checked.contains(&self.repos[i].path))
            .count();
        if check(
            ui,
            n > 0 && n == ids.len(),
            n > 0 && n < ids.len(),
            title,
            ids.is_empty(),
        ) {
            for &i in ids {
                let path = &self.repos[i].path;
                if n == ids.len() {
                    self.checked.remove(path);
                } else {
                    self.checked.insert(path.clone());
                }
            }
            self.anchor = None;
        }
    }

    fn repo_search(&mut self, ui: &mut Ui<'_>) {
        ui.text_input(&mut self.search)
            .icon(IconName::Search)
            .aria_label("搜索仓库")
            .clearable()
            .w_fill()
            .placeholder("搜索仓库、路径或分支");
        let trigger = ui
            .button("筛选")
            .icon(IconName::Filter)
            .icon_only()
            .when(self.filter == Filter::All, |b| b.ghost())
            .tooltip("筛选仓库")
            .response();
        ui.dropdown_menu(&trigger).children(|ui| {
            for (f, name) in [
                (Filter::All, "全部仓库"),
                (Filter::Attention, "需关注"),
                (Filter::Changes, "有未提交改动"),
            ] {
                if ui.menu_item(name).checked(self.filter == f).clicked() {
                    self.filter = f;
                }
            }
        });
    }

    pub fn repo_panel(&mut self, ui: &mut Ui<'_>, stacked: bool) {
        // The modifier may be released between pointer down and the click,
        // or between a key event and the redraw that consumes it.
        let input = ui.input();
        if input.pressed {
            self.shift_on_press = input.shift;
        }
        let extend = input.shift
            || (input.released && self.shift_on_press)
            || input.shortcuts.contains(&Shortcut::new(Key::Space).shift())
            || input.shortcuts.contains(&Shortcut::new(Key::Enter).shift());
        let t = ui.theme();
        let bg = t.background;
        let shade = |light, dark| Color::hex(if t.is_dark() { dark } else { light });
        let group_bg = shade(0xe6eaf0, 0x303747);
        let hover_bg = shade(0xf0f5fc, 0x252e40);
        let selected_bg = shade(0xdfeafc, 0x2b4268);
        let narrow = ui.available_width() < 310.;
        ui.column().fill().bg(bg).children(|ui| {
            ui.row().w_fill().h(32).px(8).gap(4).children(|ui| {
                ui.text("本地仓库").font_semibold().text_size(13);
                ui.badge(self.repos.len());
                if stacked {
                    self.repo_search(ui);
                } else {
                    ui.spacer();
                }
                if icon(ui, IconName::Folders, "管理分组") {
                    self.open(Dialog::groups());
                }
                if icon(ui, IconName::Plus, "添加、扫描或克隆仓库") {
                    self.open(Dialog::add());
                }
            });
            if !stacked {
                ui.row()
                    .w_fill()
                    .h(32)
                    .px(8)
                    .gap(4)
                    .children(|ui| self.repo_search(ui));
            }
            let rows = self.entries();
            let mut visible: Vec<_> = rows
                .iter()
                .filter_map(|r| {
                    if let Entry::Repo(_, i) = r {
                        Some(*i)
                    } else {
                        None
                    }
                })
                .collect();
            visible.sort_unstable();
            visible.dedup();
            ui.row().w_fill().h(30).px(8).gap(4).children(|ui| {
                self.group_check(ui, &visible, "选择当前可见的仓库");
                if self.checked.is_empty() {
                    ui.text(format_args!("{} 个可见", visible.len()))
                        .text_size(12)
                        .muted();
                    if self.filter != Filter::All && ui.button("清除筛选").link().small().clicked()
                    {
                        self.filter = Filter::All;
                    }
                } else {
                    let hidden = self.checked.len()
                        - visible
                            .iter()
                            .filter(|&&i| self.checked.contains(&self.repos[i].path))
                            .count();
                    let suffix = if hidden > 0 {
                        format!(" · 隐藏 {hidden}")
                    } else {
                        String::new()
                    };
                    ui.text(format_args!("选中 {}{}", self.checked.len(), suffix))
                        .truncate()
                        .text_size(12)
                        .text_color(t.accent);
                    if icon(ui, IconName::Close, "取消选择") {
                        self.checked.clear();
                        self.anchor = None;
                    }
                    ui.spacer();
                    let move_selected = ui
                        .button("移动分组")
                        .icon(IconName::Folders)
                        .icon_only()
                        .ghost()
                        .tooltip("移动所选仓库到分组")
                        .response();
                    ui.dropdown_menu(&move_selected).children(|ui| {
                        let paths: Vec<_> = self.checked.iter().cloned().collect();
                        self.move_menu(ui, &paths);
                    });
                    if icon(ui, IconName::Download, "抓取所选") {
                        self.start_batch(self.targets(true), true);
                    }
                    if icon(ui, IconName::Sync, "同步所选") {
                        self.start_batch(self.targets(true), false);
                    }
                }
            });
            ui.separator();
            if rows.is_empty() {
                empty(ui, IconName::Search, "没有符合条件的仓库");
                return;
            }
            let repo_padding = match rows.first() {
                Some(Entry::Heading(..)) if narrow => 12,
                Some(Entry::Heading(..)) => 16,
                _ => 8,
            };
            let titles = repo_titles(self.repos.iter());
            let common: HashSet<String> = {
                let mut seen = HashSet::new();
                self.repos
                    .iter()
                    .filter(|r| !seen.insert(&r.common_dir))
                    .map(|r| r.common_dir.clone())
                    .collect()
            };
            ui.list(rows.len())
                .fill()
                .row_height(ROW_HEIGHT)
                .show(|ui, i| match &rows[i] {
                    Entry::Heading(group, ids) => {
                        let collapsed = self.collapsed.contains(group);
                        let drop = ui.is_dragging() && *group != Group::Pinned;
                        let (name_clicked, line) = ui
                            .row()
                            .w_fill()
                            .h(ROW_HEIGHT)
                            .px(8)
                            .gap(4)
                            .bg(if drop {
                                group_bg.mix(t.accent, 0.15)
                            } else {
                                group_bg
                            })
                            .hover(|s| s.bg(group_bg.mix(t.accent, if drop { 0.25 } else { 0.06 })))
                            .children_with_response(|ui| {
                                ui.row()
                                    .absolute()
                                    .inset_x(0)
                                    .bottom(0)
                                    .h(1)
                                    .bg(group_bg.mix(t.foreground, 0.10));
                                self.group_check(ui, ids, group.name());
                                ui.icon(if collapsed {
                                    IconName::ChevronRight
                                } else {
                                    IconName::ChevronDown
                                })
                                .size(12);
                                if *group == Group::Pinned {
                                    ui.icon(IconName::Pin).size(13);
                                }
                                let name = truncated(
                                    ui,
                                    group.name(),
                                    Font::ui(12.).weight(cpui::FontWeight::BOLD),
                                    t.foreground,
                                );
                                ui.text(ids.len()).text_size(11).muted();
                                name.clicked()
                            });
                        if (line.clicked() || name_clicked) && !self.collapsed.remove(group) {
                            self.collapsed.insert(group.clone());
                        }
                        if drop {
                            if let Some(paths) = ui.drop_target::<Vec<String>>(&line).drop() {
                                self.edit_group(GroupEdit::Move {
                                    paths,
                                    group: group.target(),
                                });
                            }
                        }
                    }
                    Entry::Repo(group, index) => {
                        let repo = self.repos[*index].clone();
                        let display = titles.get(&repo.path).unwrap_or(&repo.name);
                        let selected = repo.path == self.selected;
                        let checked = self.checked.contains(&repo.path);
                        let color = if selected {
                            selected_bg
                        } else if checked {
                            bg.mix(selected_bg, 0.55)
                        } else {
                            bg
                        };
                        let hover = if selected || checked {
                            color.mix(t.accent, 0.055)
                        } else {
                            hover_bg
                        };
                        ui.key((group, &repo.path), |ui| {
                            ui.row()
                                .w_fill()
                                .h(ROW_HEIGHT)
                                .pl(repo_padding)
                                .pr(4)
                                .gap(4)
                                .bg(color)
                                .hover(|s| s.bg(hover))
                                .children(|ui| {
                                    if check(ui, checked, false, display, false) {
                                        self.toggle(&rows, i, extend);
                                    }
                                    let stat = self.statuses.get(&repo.path);
                                    let fail = self.failures.get(&repo.path);
                                    let busy = self.operation_pending(&repo.path);
                                    let label = if busy {
                                        "操作中".into()
                                    } else if fail.is_some() {
                                        "读取失败".into()
                                    } else {
                                        match stat {
                                            Some(s) if narrow && s.kind == StatusKind::Ahead => {
                                                format!("↑{}", s.ahead)
                                            }
                                            Some(s) if narrow && s.kind == StatusKind::Behind => {
                                                format!("↓{}", s.behind)
                                            }
                                            Some(s) if narrow && s.kind == StatusKind::Diverged => {
                                                format!("↑{} ↓{}", s.ahead, s.behind)
                                            }
                                            Some(s) => status_label(s),
                                            None => "读取中".into(),
                                        }
                                    };
                                    let fg = if fail.is_some() {
                                        t.danger
                                    } else {
                                        stat.map(|s| status_color(t, s))
                                            .unwrap_or(t.muted_foreground)
                                    };
                                    let pointer = ui.pointer();
                                    let mut tooltip = None;
                                    let row = ui
                                        .canvas(Sizing::FILL, ROW_HEIGHT)
                                        .focusable()
                                        .keys(&[Key::Enter, Key::Space])
                                        .aria_label(format_args!("{display} {label}"))
                                        .paint(|p| {
                                            tooltip = draw_repo(
                                                p,
                                                (&repo, display),
                                                stat,
                                                selected,
                                                common.contains(&repo.common_dir),
                                                (&label, fg),
                                                pointer,
                                            );
                                        });
                                    if let Some(tooltip) = tooltip {
                                        ui.tooltip(&row, tooltip);
                                    }
                                    if !self.groups.is_empty() {
                                        ui.drag_source(&row, || self.move_paths(&repo));
                                    }
                                    if row.clicked() || ui.key_pressed_on(&row, Key::Enter) {
                                        if extend {
                                            self.toggle(&rows, i, true);
                                        } else {
                                            self.anchor = Some((group.clone(), repo.path.clone()));
                                            self.select_repo(repo.path.clone());
                                        }
                                    }
                                    if ui.key_pressed_on(&row, Key::Space) {
                                        self.toggle(&rows, i, extend);
                                    }
                                    ui.context_menu(&row)
                                        .children(|ui| self.repo_menu(ui, &repo));
                                    let menu = ui
                                        .button("仓库操作")
                                        .icon(IconName::More)
                                        .icon_only()
                                        .small()
                                        .ghost()
                                        .tooltip("仓库操作")
                                        .response();
                                    ui.dropdown_menu(&menu)
                                        .children(|ui| self.repo_menu(ui, &repo));
                                });
                        });
                    }
                });
            ui.drag_preview(|ui| {
                if let Some(value) = ui.drag_payload::<Vec<String>>() {
                    ui.badge(format!("移动 {} 个仓库", value.len())).primary();
                }
            });
        });
    }

    pub fn targets(&self, selected: bool) -> Vec<Repo> {
        self.repos
            .iter()
            .filter(|r| !selected || self.checked.contains(&r.path))
            .cloned()
            .collect()
    }
}

#[test]
fn a_pin_and_its_group_row_share_one_selection_even_when_a_range_crosses_both() {
    let temp = tempfile::tempdir().unwrap();
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let mut app = Desktop::new(Arc::new(service), Preferences::default());
    app.repos = ["alpha", "beta", "gamma"]
        .map(|name| Repo {
            name: name.to_owned(),
            path: name.to_owned(),
            common_dir: name.to_owned(),
            pinned: name == "beta",
            sync_disabled: false,
        })
        .into();
    app.groups.push(RepoGroup {
        name: "一组".into(),
        paths: vec!["alpha".into(), "beta".into()],
    });
    let rows = app.entries();
    let from = rows
        .iter()
        .position(|r| matches!(r, Entry::Repo(Group::Pinned, 1)))
        .unwrap();
    let to = rows
        .iter()
        .position(|r| matches!(r, Entry::Repo(_, 2)))
        .unwrap();
    app.toggle(&rows, from, false);
    app.toggle(&rows, to, true);
    assert_eq!(app.checked.len(), 3);
    assert_eq!(app.targets(true).len(), 3);
    let copy = rows
        .iter()
        .position(|r| matches!(r, Entry::Repo(Group::Custom(_), 1)))
        .unwrap();
    app.toggle(&rows, copy, false);
    assert!(!app.checked.contains("beta"));
    app.search = "gamma".into();
    let filtered = app.entries();
    let only = filtered
        .iter()
        .position(|r| matches!(r, Entry::Repo(_, 2)))
        .unwrap();
    app.toggle(&filtered, only, true);
    assert_eq!(app.checked, HashSet::from(["alpha".into()]));
}
