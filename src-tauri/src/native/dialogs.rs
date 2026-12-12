use super::*;
use operations::{stage, Outcome};
use sourceneo_lib::{
    network::NetworkSettings,
    tools::{self, ToolSettings, ToolSuggestions},
};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub struct Modal {
    pub id: u64,
    pub dialog: Option<Dialog>,
    pub pending: bool,
    pub error: String,
    branch_read: Arc<()>,
}
impl Modal {
    pub fn close(&mut self) {
        *self = Self::default();
    }
    pub fn open(&self) -> bool {
        self.dialog.is_some()
    }
}

#[derive(Clone)]
pub enum Confirm {
    RemoveRepo(Repo),
    Branch(Repo, String, bool),
    RemoteBranch {
        repo: Repo,
        target: RemoteBranch,
        search: String,
        name: String,
    },
    Worktree(String, Worktree, bool),
    Stash(String, StashEntry),
    Group(String),
    Stop,
}

impl Confirm {
    fn message(&self) -> String {
        match self {
            Self::RemoveRepo(r) => format!(
                "从列表移除「{}」？\n\n{}\n\n磁盘上的文件都会保留。",
                r.name, r.path
            ),
            Self::Branch(repo, name, false) => format!(
                "删除「{}」里的本地分支 {name}？\n\n远端分支会保留。",
                repo.name
            ),
            Self::Branch(repo, name, true) => format!(
                "「{}」里的分支 {name} 还有未合并的提交。强制删除后，这些提交可能无法找回。",
                repo.name
            ),
            Self::RemoteBranch { repo, target, .. } => format!(
                "确定要删除远端「{}」上的分支「{}」吗？\n\n仓库路径　{}\n分支提交　{}\n\n这会影响所有协作者。本地分支会保留。",
                target.remote, target.branch, repo.path, short(&target.oid)
            ),
            Self::Worktree(_, tree, false) => format!(
                "删除这个工作树和它的目录？\n\n{}\n\n分支会保留。",
                tree.path
            ),
            Self::Worktree(_, tree, true) => format!(
                "强制删除工作树？\n\n{}\n\n这会移除锁和目录，工作树中未提交、未跟踪的文件都会丢失。",
                tree.path
            ),
            Self::Stash(path, entry) => format!(
                "删除 {}？\n\n{path}\n{} · {}\n\n这份改动可能无法恢复。",
                entry.reference, short(&entry.hash), entry.message
            ),
            Self::Group(name) => format!(
                "删除「{name}」分组？\n\n里面的仓库将移到未分组，仓库文件会保留。"
            ),
            Self::Stop => "停止排队？\n\n已经开始的 Git 操作会继续执行，剩余的仓库将跳过。".into(),
        }
    }
}

#[derive(Default)]
pub struct Acquire {
    mode: usize,
    path: String,
    url: String,
    name: String,
    depth: usize,
    scan: Option<ScanResult>,
    pub(super) selected: HashSet<String>,
    cancel_clone: Arc<AtomicBool>,
}

fn unregistered(scan: &ScanResult, existing: &[Repo]) -> HashSet<String> {
    let paths: HashSet<_> = existing.iter().map(|r| r.path.as_str()).collect();
    scan.repos
        .iter()
        .filter(|r| !paths.contains(r.path.as_str()))
        .map(|r| r.path.clone())
        .collect()
}
pub struct Settings {
    tab: usize,
    network: NetworkSettings,
    manual_proxy: bool,
    domain: String,
    tools: ToolSettings,
    suggestions: Option<ToolSuggestions>,
}

pub enum Dialog {
    Acquire(Acquire),
    Groups {
        name: String,
        old: Option<String>,
    },
    Confirm(Confirm),
    Branches {
        repo: Repo,
        list: Vec<Branch>,
        search: String,
        name: String,
    },
    Settings(Settings),
    Status(Repo),
    Attention,
    Batch,
    Preview(Repo, Option<Box<SyncPreview>>),
    Fetch(Repo, Vec<String>),
}

impl Dialog {
    pub fn add() -> Self {
        Self::acquire(0)
    }
    pub fn acquire(mode: usize) -> Self {
        Self::Acquire(Acquire {
            mode,
            depth: 3,
            ..Acquire::default()
        })
    }
    pub fn groups() -> Self {
        Self::Groups {
            name: String::new(),
            old: None,
        }
    }
    fn title(&self) -> String {
        match self {
            Self::Acquire(_) => "添加仓库".into(),
            Self::Groups { .. } => "管理分组".into(),
            Self::Confirm(_) => "请确认操作".into(),
            Self::Branches { repo, .. } => format!("分支 · {}", repo.name),
            Self::Settings(_) => "设置".into(),
            Self::Status(repo) => format!("仓库状态 · {}", repo.name),
            Self::Attention => "需关注的仓库".into(),
            Self::Batch => "批量任务".into(),
            Self::Preview(repo, _) => format!("同步预览 · {}", repo.name),
            Self::Fetch(repo, _) => format!("选择抓取的远端 · {}", repo.name),
        }
    }
}

impl Desktop {
    pub fn open(&mut self, dialog: Dialog) {
        self.modal = Modal {
            id: self.serial(),
            dialog: Some(dialog),
            ..Modal::default()
        };
        self.jobs.waker.wake();
    }

    pub fn confirm(&mut self, kind: Confirm) {
        self.open(Dialog::Confirm(kind));
    }

    pub fn modal_error(&mut self, id: u64, err: GitError) {
        if self.modal.id == id && id != 0 {
            self.modal.error = err.message;
            self.modal.pending = false;
        } else {
            self.error(err);
        }
    }

    pub fn modal_ui(&mut self, ui: &mut Ui<'_>) {
        let key = "panel";
        let Some(mut dialog) = self.modal.dialog.take() else {
            if ui.is_dialog_open(key) {
                ui.close_dialog(key);
            }
            return;
        };
        let id = self.modal.id;
        if !ui.is_dialog_open(key) {
            ui.open_dialog(key);
        }
        let is_confirmation = matches!(dialog, Dialog::Confirm(_));
        let title = dialog.title();
        let mut body = |ui: &mut Ui<'_>| {
            ui.key(id, |ui| {
                let t = ui.theme();
                if !self.modal.error.is_empty() {
                    ui.scroll().w_fill().max_h(96).children(|ui| {
                        ui.text(&self.modal.error)
                            .text_color(t.danger)
                            .w_fill()
                            .selectable();
                    });
                }
                match &mut dialog {
                    Dialog::Acquire(a) => self.acquire_ui(ui, a),
                    Dialog::Settings(s) => self.settings_ui(ui, s),
                    Dialog::Branches {
                        repo,
                        list,
                        search,
                        name,
                    } => self.branch_ui(ui, repo, list, search, name),
                    Dialog::Groups { name, old } => self.group_ui(ui, name, old),
                    Dialog::Confirm(action) => {
                        ui.text(action.message()).w_fill().selectable();
                        ui.row().w_fill().gap(6).justify_end().children(|ui| {
                            if ui.button("取消").disabled(self.modal.pending).clicked() {
                                self.dismiss_confirm(action);
                            }
                            let label = match action {
                                Confirm::Stop => "停止排队",
                                Confirm::RemoveRepo(_) => "移除",
                                Confirm::RemoteBranch { .. } => "确认删除远端分支",
                                Confirm::Worktree(_, _, true) | Confirm::Branch(_, _, true) => {
                                    "强制删除"
                                }
                                _ => "删除",
                            };
                            if ui
                                .button(label)
                                .danger()
                                .disabled(self.modal.pending)
                                .clicked()
                            {
                                self.perform(action.clone());
                            }
                        });
                    }
                    Dialog::Attention => self.attention_ui(ui),
                    Dialog::Batch => self.batch_ui(ui),
                    Dialog::Status(repo) => self.status_ui(ui, repo),
                    Dialog::Preview(repo, preview) => self.preview_ui(ui, repo, preview.as_deref()),
                    Dialog::Fetch(repo, remotes) => {
                        if remotes.is_empty() {
                            waiting(ui, "正在读取远端…");
                            return;
                        }
                        ui.text("请选择要抓取的远端，工作区和本地分支会保持不变。")
                            .muted();
                        ui.scroll().fill().children(|ui| {
                            for remote in remotes {
                                if ui
                                    .button(&*remote)
                                    .icon(IconName::Cloud)
                                    .w_fill()
                                    .ghost()
                                    .clicked()
                                {
                                    self.remote(
                                        repo.path.clone(),
                                        true,
                                        Some(remote.clone()),
                                        false,
                                    );
                                    self.modal.close();
                                }
                            }
                        });
                    }
                }
            });
        };
        if is_confirmation {
            ui.dialog(key).title(title).children(&mut body);
        } else {
            ui.sheet(key).title(title).size(480).children(|ui| {
                body(ui);
            });
        }
        if self.modal.id == id {
            if ui.dialog_dismissed(key) && !self.modal.pending {
                if let Dialog::Confirm(action @ Confirm::RemoteBranch { .. }) = &dialog {
                    self.dismiss_confirm(action);
                } else {
                    self.modal.close();
                }
            } else {
                self.modal.dialog = Some(dialog);
            }
        }
        if !self.modal.open() {
            ui.close_dialog(key);
        }
    }

    pub fn branches(&mut self, repo: &Repo) {
        self.open_branches(repo, String::new(), String::new());
    }

    fn open_branches(&mut self, repo: &Repo, search: String, name: String) {
        self.open(Dialog::Branches {
            repo: repo.clone(),
            list: vec![],
            search,
            name,
        });
        self.reload_branches(repo.path.clone());
    }

    pub(super) fn reload_branches(&mut self, path: String) {
        self.modal.pending = true;
        self.modal.error.clear();
        self.jobs.read_latest(
            &mut self.modal.branch_read,
            move |s| s.branches(&path),
            |app, r| {
                app.modal.pending = false;
                if let Some(Dialog::Branches { list, .. }) = &mut app.modal.dialog {
                    match r {
                        Ok(result) => *list = result,
                        Err(e) => {
                            list.clear();
                            app.modal.error = e.message;
                        }
                    }
                }
            },
        );
    }

    pub fn fetch(&mut self, repo: &Repo) {
        let repo = repo.clone();
        let path = repo.path.clone();
        if !self.busy.insert(path.clone()) {
            return;
        }
        self.open(Dialog::Fetch(repo.clone(), vec![]));
        let id = self.modal.id;
        self.jobs.run(
            move |s| s.fetch_remotes(&path),
            move |app, r| {
                app.busy.remove(&repo.path);
                if app.modal.id != id {
                    return;
                }
                app.modal.close();
                match r {
                    Ok(remotes) if remotes.len() > 1 => app.open(Dialog::Fetch(repo, remotes)),
                    Ok(remotes) => app.remote(repo.path, true, remotes.into_iter().next(), false),
                    Err(e) => app.error(e),
                }
            },
        );
    }

    pub fn sync_preview(&mut self, repo: &Repo) {
        self.open(Dialog::Preview(repo.clone(), None));
        let id = self.modal.id;
        let path = repo.path.clone();
        self.jobs.run(
            move |s| s.preview(&path),
            move |app, r| {
                if app.modal.id != id {
                    return;
                }
                match r {
                    Ok(value) => {
                        if let Some(Dialog::Preview(_, preview)) = &mut app.modal.dialog {
                            *preview = Some(Box::new(value));
                        }
                    }
                    Err(e) => app.modal_error(id, e),
                }
            },
        );
    }

    fn dismiss_confirm(&mut self, action: &Confirm) {
        match action {
            Confirm::Stop => self.open(Dialog::Batch),
            Confirm::Group(_) => self.open(Dialog::groups()),
            Confirm::Branch(repo, ..) => self.branches(repo),
            Confirm::RemoteBranch {
                repo, search, name, ..
            } => {
                self.open_branches(repo, search.clone(), name.clone());
            }
            _ => self.modal.close(),
        }
    }

    fn perform(&mut self, action: Confirm) {
        let path = match &action {
            Confirm::Stop => {
                if let Some(batch) = &mut self.batch {
                    batch.stop();
                }
                self.open(Dialog::Batch);
                return;
            }
            Confirm::Group(group) => {
                self.open(Dialog::groups());
                self.edit_group(GroupEdit::Remove {
                    group: group.clone(),
                });
                return;
            }
            Confirm::Branch(r, ..)
            | Confirm::RemoteBranch { repo: r, .. }
            | Confirm::RemoveRepo(r) => r.path.clone(),
            Confirm::Worktree(p, ..) | Confirm::Stash(p, ..) => p.clone(),
        };
        if !self.busy.insert(path.clone()) {
            self.modal.error = "仓库正在操作，请稍后重试".into();
            return;
        }
        let id = self.modal.id;
        self.modal.pending = true;
        let task = action.clone();
        self.jobs.run(
            move |s| match task {
                Confirm::Branch(r, name, force) => s.delete_branch(&r.path, &name, force),
                Confirm::RemoteBranch { repo, target, .. } => {
                    s.delete_remote_branch(&repo.path, &target)
                }
                Confirm::RemoveRepo(r) => s.remove(&r.path),
                Confirm::Worktree(p, tree, force) => s.remove_worktree(&p, &tree.path, force),
                Confirm::Stash(p, e) => s.drop_stash(&p, &e.reference, &e.hash),
                _ => unreachable!(),
            },
            move |app, result| {
                app.busy.remove(&path);
                if app.modal.id == id {
                    app.modal.pending = false;
                }
                match result {
                    Ok(()) => {
                        if app.modal.id == id {
                            app.dismiss_confirm(&action);
                        }
                        app.update_repos(None);
                        app.after_operation(&path);
                        if let Confirm::RemoteBranch { target, .. } = &action {
                            app.notice(format!(
                                "已删除远端分支 {}/{}",
                                target.remote, target.branch
                            ));
                        } else {
                            app.notice("操作完成");
                        }
                    }
                    Err(e) => {
                        if app.modal.id == id {
                            match action {
                                Confirm::RemoteBranch { .. } => app.dismiss_confirm(&action),
                                Confirm::Branch(repo, name, false) if e.kind == "unmerged" => {
                                    app.confirm(Confirm::Branch(repo, name, true))
                                }
                                Confirm::Worktree(p, tree, false)
                                    if matches!(e.kind.as_str(), "dirty" | "locked") =>
                                {
                                    app.confirm(Confirm::Worktree(p, tree, true))
                                }
                                _ => (),
                            }
                            app.modal.error = e.message;
                        } else {
                            app.error(e);
                        }
                        app.update_repos(None);
                    }
                }
            },
        );
    }

    fn branch_ui(
        &mut self,
        ui: &mut Ui<'_>,
        repo: &Repo,
        list: &[Branch],
        search: &mut String,
        name: &mut String,
    ) {
        let t = ui.theme();
        let pending = self.modal.pending || self.operation_pending(&repo.path);
        let mut switch = None;
        ui.row().w_fill().gap(6).children(|ui| {
            ui.text_input(search)
                .icon(IconName::Search)
                .w_fill()
                .placeholder("搜索本地和远程分支")
                .clearable();
            if icon(ui, IconName::Refresh, "重新加载分支") && !pending {
                self.reload_branches(repo.path.clone());
            }
        });
        let query = search.to_lowercase();
        let branches: Vec<_> = list
            .iter()
            .filter(|b| b.name.to_lowercase().contains(&query))
            .collect();
        if list.is_empty() && pending {
            waiting(ui, "正在加载分支…");
        } else if branches.is_empty() {
            empty(ui, IconName::GitBranch, "没有匹配的分支");
        } else {
            ui.list(branches.len()).row_height(30).fill().show(|ui, i| {
                let b = branches[i];
                ui.row()
                    .fill()
                    .px(6)
                    .gap(6)
                    .hover(|s| s.bg(t.muted))
                    .children(|ui| {
                        ui.icon(if b.remote {
                            IconName::Cloud
                        } else {
                            IconName::GitBranch
                        })
                        .size(15)
                        .text_color(t.muted_foreground);
                        truncated(ui, &b.name, Font::mono(12.), t.foreground);
                        if b.current {
                            chip(ui, "当前", t.success);
                        } else {
                            if ui
                                .button(if b.remote {
                                    "跟踪并切换"
                                } else {
                                    "切换"
                                })
                                .disabled(pending)
                                .small()
                                .clicked()
                            {
                                switch = Some((b.reference.clone(), false));
                            }
                            let label = if b.remote {
                                "删除远端分支"
                            } else {
                                "删除本地分支"
                            };
                            let unresolved = b.remote && b.target.is_none();
                            if ui
                                .button(label)
                                .aria_label(format_args!("{label} {}", b.name))
                                .icon(IconName::Trash)
                                .icon_only()
                                .ghost()
                                .tooltip(if unresolved {
                                    "无法确定对应的远端分支"
                                } else {
                                    label
                                })
                                .disabled(pending || unresolved)
                                .clicked()
                            {
                                if !b.remote {
                                    self.confirm(Confirm::Branch(
                                        repo.clone(),
                                        b.name.clone(),
                                        false,
                                    ));
                                } else if let Some(target) = &b.target {
                                    self.confirm(Confirm::RemoteBranch {
                                        repo: repo.clone(),
                                        target: target.clone(),
                                        search: search.clone(),
                                        name: name.clone(),
                                    });
                                }
                            }
                        }
                    });
            });
        }
        ui.separator();
        section(ui, "从当前提交新建分支");
        ui.row().w_fill().gap(6).children(|ui| {
            ui.text_input(name)
                .w_fill()
                .placeholder("新分支名称")
                .disabled(self.modal.pending && self.busy.contains(&repo.path));
            if ui
                .button("创建并切换")
                .disabled(pending || name.trim().is_empty())
                .primary()
                .clicked()
            {
                switch = Some((name.trim().to_owned(), true));
            }
        });
        if let Some((reference, create)) = switch {
            let path = repo.path.clone();
            if !self.busy.insert(path.clone()) {
                return;
            }
            self.modal.pending = true;
            self.modal.error.clear();
            let id = self.modal.id;
            let key = path.clone();
            self.jobs.run(
                move |s| s.switch_branch(&key, &reference, create),
                move |app, r| {
                    app.busy.remove(&path);
                    if app.modal.id == id {
                        app.modal.pending = false;
                    }
                    match r {
                        Ok(status) => {
                            app.notice(format!("已切换到 {}", status.branch));
                            if app.selected == path {
                                app.feed = Feed::default();
                            }
                            app.statuses.insert(path.clone(), status);
                            if app.modal.id == id {
                                app.modal.close();
                            }
                        }
                        Err(e) => app.modal_error(id, e),
                    }
                    app.after_operation(&path);
                },
            );
        }
    }

    fn group_ui(&mut self, ui: &mut Ui<'_>, name: &mut String, old: &mut Option<String>) {
        let pending = self.modal.pending;
        let t = ui.theme();
        ui.row().w_fill().gap(6).children(|ui| {
            let submit = ui
                .text_input(name)
                .placeholder("分组名称")
                .w_fill()
                .clearable()
                .disabled(pending)
                .submitted();
            if (ui
                .button(if old.is_some() {
                    "保存"
                } else {
                    "新建分组"
                })
                .primary()
                .disabled(pending || name.trim().is_empty())
                .clicked()
                || submit)
                && !pending
            {
                let new = name.trim().to_owned();
                let edit = match old {
                    Some(group) => GroupEdit::Rename {
                        group: group.clone(),
                        name: new,
                    },
                    None => GroupEdit::Create { name: new },
                };
                self.edit_group(edit);
            }
            if old.is_some() && icon(ui, IconName::Close, "取消重命名") {
                *old = None;
                name.clear();
            }
        });
        ui.text("将仓库拖到分组标题可以移动它，也可以从仓库菜单移动勾选的仓库。")
            .text_size(12)
            .muted();
        ui.list(self.groups.len())
            .fill()
            .row_height(30)
            .show(|ui, i| {
                let group = self.groups[i].name.clone();
                let count = self.groups[i].paths.len();
                ui.row().fill().gap(6).children(|ui| {
                    ui.icon(IconName::Folder).size(15);
                    truncated(ui, &group, Font::ui(12.), t.foreground);
                    ui.badge(count);
                    if icon(ui, IconName::Edit, "重命名") && !pending {
                        *old = Some(group.clone());
                        name.clone_from(&group);
                    }
                    if icon(ui, IconName::Trash, "删除分组") && !pending {
                        self.confirm(Confirm::Group(group.clone()));
                    }
                });
            });
    }

    fn acquire_ui(&mut self, ui: &mut Ui<'_>, a: &mut Acquire) {
        let pending = self.modal.pending;
        let id = self.modal.id;
        if ui
            .tabs(
                &mut a.mode,
                &[(0, "本地仓库"), (1, "扫描目录"), (2, "远程克隆")],
            )
            .disabled(pending)
            .changed()
        {
            self.modal.error.clear();
        }
        if a.mode == 2 {
            section(ui, "远程地址");
            if ui
                .text_input(&mut a.url)
                .w_fill()
                .clearable()
                .disabled(pending)
                .aria_label("输入远程地址")
                .placeholder("HTTPS、SSH 或 git@host:path")
                .changed()
            {
                a.name = a
                    .url
                    .trim_end_matches('/')
                    .rsplit(['/', ':'])
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches(".git")
                    .to_owned();
            }
        }
        section(
            ui,
            match a.mode {
                0 => "仓库或工作树路径",
                1 => "扫描的父目录",
                _ => "目标父目录",
            },
        );
        let before = a.path.clone();
        choose_path(ui, &mut a.path, "repo-folder", true, pending);
        if a.path != before {
            a.scan = None;
            a.selected.clear();
        }
        match a.mode {
            0 => {
                ui.text("可以直接粘贴路径。SourceNeo 会找到 Git 仓库的根目录。")
                    .muted();
                ui.spacer();
                if ui
                    .button("添加仓库")
                    .primary()
                    .w_fill()
                    .disabled(a.path.is_empty() || pending)
                    .clicked()
                {
                    self.modal.error.clear();
                    self.import(vec![a.path.clone()]);
                }
            }
            1 => {
                ui.row().w_fill().gap(6).children(|ui| {
                    ui.text("扫描深度").muted();
                    if ui
                        .select(
                            &mut a.depth,
                            &[
                                (1, "1 层"),
                                (2, "2 层"),
                                (3, "3 层"),
                                (4, "4 层"),
                                (5, "5 层"),
                                (6, "6 层"),
                            ],
                        )
                        .disabled(pending)
                        .changed()
                    {
                        a.scan = None;
                        a.selected.clear();
                    }
                    ui.spacer();
                    if ui
                        .button("扫描")
                        .aria_label("扫描仓库")
                        .icon(IconName::Search)
                        .disabled(a.path.is_empty() || pending)
                        .clicked()
                    {
                        self.modal.pending = true;
                        self.modal.error.clear();
                        a.scan = None;
                        a.selected.clear();
                        let root = a.path.clone();
                        let depth = a.depth;
                        self.jobs.run(
                            move |s| s.scan(&root, depth),
                            move |app, r| {
                                if app.modal.id != id {
                                    return;
                                }
                                app.modal.pending = false;
                                match r {
                                    Ok(result) => {
                                        if let Some(Dialog::Acquire(a)) = &mut app.modal.dialog {
                                            a.selected = unregistered(&result, &app.repos);
                                            a.scan = Some(result);
                                        }
                                    }
                                    Err(e) => app.modal_error(id, e),
                                }
                            },
                        );
                    }
                });
                if let Some(result) = &a.scan {
                    ui.row().w_fill().gap(6).children(|ui| {
                        ui.text(format!("找到 {} 个仓库", result.repos.len()))
                            .font_medium();
                        if result.truncated {
                            ui.badge("达到扫描上限").warning();
                        }
                        ui.spacer();
                        if ui
                            .button("全选")
                            .small()
                            .ghost()
                            .disabled(pending)
                            .clicked()
                        {
                            a.selected = unregistered(result, &self.repos);
                        }
                        if ui
                            .button("清空")
                            .small()
                            .ghost()
                            .disabled(pending)
                            .clicked()
                        {
                            a.selected.clear();
                        }
                    });
                    if !result.warnings.is_empty() {
                        ui.scroll().w_fill().max_h(60).children(|ui| {
                            ui.text(result.warnings.join("\n")).muted().selectable();
                        });
                    }
                    let t = ui.theme();
                    ui.list(result.repos.len())
                        .fill()
                        .row_height(40)
                        .show(|ui, i| {
                            let r = &result.repos[i];
                            ui.row().fill().gap(6).children(|ui| {
                                let added = self.repos.iter().any(|p| p.path == r.path);
                                if check_repo(ui, r, &a.selected, pending || added)
                                    && !a.selected.remove(&r.path)
                                {
                                    a.selected.insert(r.path.clone());
                                }
                                ui.column().w_fill().gap(2).children(|ui| {
                                    truncated(ui, &r.name, Font::ui(12.), t.foreground);
                                    truncated(ui, &r.path, Font::mono(11.), t.muted_foreground);
                                });
                                if added {
                                    ui.badge("已添加");
                                }
                            });
                        });
                    if ui
                        .button(format!("添加选中的 {} 个仓库", a.selected.len()))
                        .primary()
                        .w_fill()
                        .disabled(pending || a.selected.is_empty())
                        .clicked()
                    {
                        self.import(
                            result
                                .repos
                                .iter()
                                .filter(|r| a.selected.contains(&r.path))
                                .map(|r| r.path.clone())
                                .collect(),
                        );
                    }
                } else if pending {
                    waiting(ui, "正在扫描…");
                } else {
                    ui.text("扫描只读取本地仓库，确认后才会加入列表。").muted();
                }
            }
            _ => {
                section(ui, "新目录名称");
                ui.text_input(&mut a.name).w_fill().disabled(pending);
                ui.text("克隆只会写入新目录。认证使用系统 Git 的凭据助手或 SSH。取消或失败时，已写入的文件会保留。").muted();
                ui.spacer();
                if pending {
                    ui.row().w_fill().gap(6).children(|ui| {
                        ui.spinner().size(16);
                        let cancelling = a.cancel_clone.load(Ordering::Relaxed);
                        ui.text(if cancelling {
                            "正在取消…"
                        } else {
                            "正在克隆…"
                        })
                        .muted();
                        ui.spacer();
                        if ui.button("取消克隆").disabled(cancelling).clicked() {
                            a.cancel_clone.store(true, Ordering::Relaxed);
                        }
                    });
                } else if ui
                    .button("克隆并打开")
                    .w_fill()
                    .primary()
                    .disabled(a.name.trim().is_empty() || a.url.is_empty() || a.path.is_empty())
                    .clicked()
                {
                    a.cancel_clone = Arc::default();
                    let cancel = a.cancel_clone.clone();
                    let (url, parent, name) =
                        (a.url.trim().to_owned(), a.path.clone(), a.name.clone());
                    self.modal.pending = true;
                    self.modal.error.clear();
                    self.writing += 1;
                    self.jobs.run(
                        move |s| s.clone_cancellable(&url, &parent, &name, &cancel),
                        move |app, r| {
                            app.writing -= 1;
                            match r {
                                Ok(repo) => {
                                    app.update_repos(Some(repo.path));
                                    if app.modal.id == id {
                                        app.modal.close();
                                    }
                                    app.notice("仓库已克隆");
                                }
                                Err(e) => app.modal_error(id, e),
                            }
                        },
                    );
                }
            }
        }
    }

    pub fn settings(&mut self) {
        let network = self.service.network_settings();
        self.open(Dialog::Settings(Settings {
            tab: 0,
            manual_proxy: !network.proxy.is_empty(),
            network,
            domain: String::new(),
            tools: self.service.tool_settings(),
            suggestions: None,
        }));
        let id = self.modal.id;
        self.jobs.run(
            |_| Ok(tools::suggestions(cfg!(windows))),
            move |app, r| {
                if app.modal.id == id {
                    if let Some(Dialog::Settings(s)) = &mut app.modal.dialog {
                        s.suggestions = r.ok();
                    }
                }
            },
        );
    }

    fn settings_ui(&mut self, ui: &mut Ui<'_>, s: &mut Settings) {
        let pending = self.modal.pending;
        ui.tabs(
            &mut s.tab,
            &[(0, "外观"), (1, "网络与标签"), (2, "外部工具")],
        )
        .disabled(pending);
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().gap(8).children(|ui| match s.tab {
                0 => self.appearance_ui(ui),
                1 => s.network_ui(ui, pending),
                _ => s.tools_ui(ui, pending),
            });
        });
        let mut network = s.network.clone();
        if !s.manual_proxy {
            network.proxy.clear();
        }
        let network_changed = network != self.service.network_settings()
            || !s.domain.trim().is_empty()
            || (s.manual_proxy && network.proxy.trim().is_empty());
        let tools_changed = s.tools != self.service.tool_settings();
        if !(network_changed || tools_changed) {
            if ui
                .button("完成")
                .primary()
                .w_fill()
                .disabled(pending)
                .clicked()
            {
                self.modal.close();
            }
            return;
        }
        ui.text("有未保存的设置，关闭面板将放弃这些更改。")
            .muted()
            .text_size(12);
        if !ui
            .button("保存设置")
            .primary()
            .w_fill()
            .disabled(pending)
            .clicked()
        {
            return;
        }
        if s.manual_proxy && network.proxy.trim().is_empty() {
            self.modal.error = "请填写代理地址，或者选择沿用 Git 配置。".into();
            s.tab = 1;
            return;
        }
        if !s.domain.trim().is_empty() {
            network.bypass.push(',');
            network.bypass.push_str(&s.domain);
        }
        let id = self.modal.id;
        let tools = s.tools.clone();
        self.modal.pending = true;
        self.writing += 1;
        self.jobs.run(
            move |service| {
                if network_changed {
                    service.save_network_settings(network)?;
                }
                if tools_changed {
                    service.save_tool_settings(tools)?;
                }
                Ok(())
            },
            move |app, r| {
                app.writing -= 1;
                match r {
                    Ok(()) => {
                        if app.modal.id == id {
                            app.modal.close();
                        }
                        app.notice("设置已保存");
                    }
                    Err(e) => app.modal_error(id, e),
                }
            },
        );
    }

    fn appearance_ui(&mut self, ui: &mut Ui<'_>) {
        section(ui, "颜色主题");
        if ui.segmented(&mut self.prefs.scheme).children(|seg| {
            seg.item(Scheme::System, "跟随系统").icon(IconName::Monitor);
            seg.item(Scheme::Light, "浅色").icon(IconName::Sun);
            seg.item(Scheme::Dark, "深色").icon(IconName::Moon);
        }) {
            ui.set_appearance(self.prefs.scheme.appearance());
        }
        section(ui, "仓库与内容布局");
        ui.segmented(&mut self.prefs.stacked).children(|seg| {
            seg.item(false, "左右").icon(IconName::Sidebar);
            seg.item(true, "上下").icon(IconName::PanelBottom);
        });
        section(ui, "代码差异");
        ui.segmented(&mut self.prefs.split).children(|seg| {
            seg.item(false, "统一").icon(IconName::SingleColumn);
            seg.item(true, "并排").icon(IconName::SplitView);
        });
        ui.separator();
        ui.text("快捷键").font_semibold();
        for (name, key) in [
            ("添加仓库", "O"),
            ("刷新状态和历史", "R"),
            ("搜索提交", "F"),
            ("复制选中的代码", "C"),
            ("设置", ","),
        ] {
            ui.row().w_fill().children(|ui| {
                ui.text(name);
                ui.spacer();
                let modifier = if cfg!(target_os = "macos") {
                    "⌘ "
                } else {
                    "Ctrl + "
                };
                ui.kbd(format!("{modifier}{key}"));
            });
        }
        ui.text("选中仓库后按空格勾选，按住 Shift 可连续选择。")
            .muted();
    }

    fn status_ui(&mut self, ui: &mut Ui<'_>, repo: &Repo) {
        let t = ui.theme();
        let path = &repo.path;
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                if let Some(e) = self.failures.get(path) {
                    ui.text(e).text_color(t.danger).selectable();
                }
                if let Some(s) = self.statuses.get(path) {
                    chip(ui, status_label(s), status_color(t, s));
                    ui.text(&s.message).w_fill().selectable();
                    for (key, value) in [("当前分支", &s.branch), ("HEAD", &s.head)] {
                        section(ui, key);
                        ui.text(value).mono().w_fill().selectable();
                    }
                    if let Some(upstream) = &s.upstream {
                        section(ui, "上游分支");
                        ui.text(upstream).mono().w_fill().selectable();
                    }
                    ui.text(format!(
                        "待推送 {}    待拉取 {}    改动 {} 个文件",
                        s.ahead, s.behind, s.changed
                    ));
                    if !s.conflicts.is_empty() {
                        section(ui, "冲突文件");
                        for name in &s.conflicts {
                            ui.text(name).mono().text_color(t.danger).selectable();
                        }
                    }
                }
                section(ui, "仓库路径");
                ui.text(path).w_fill().mono().selectable();
                ui.row().w_fill().gap(6).children(|ui| {
                    if ui.button("终端").icon(IconName::Terminal).clicked() {
                        self.tool(path.clone(), "terminal");
                    }
                    if ui.button("编辑器").icon(IconName::Code).clicked() {
                        self.tool(path.clone(), "editor");
                    }
                    if ui.button("复制诊断").icon(IconName::Copy).clicked() {
                        self.diagnostic(path.clone());
                    }
                });
            });
        });
        if ui.button("查看工作区改动").primary().w_fill().clicked() {
            self.select_repo(path.clone());
            self.show_tab(Tab::Changes);
            self.modal.close();
        }
    }

    fn attention_ui(&mut self, ui: &mut Ui<'_>) {
        let ids: Vec<_> = self
            .repos
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                self.failures.contains_key(&r.path)
                    || self
                        .statuses
                        .get(&r.path)
                        .is_some_and(|s| s.kind != StatusKind::Synced)
            })
            .map(|(i, _)| i)
            .collect();
        if ids.is_empty() {
            empty(ui, IconName::Check, "没有需要关注的仓库");
            return;
        }
        let t = ui.theme();
        let mut chosen = None;
        let titles = repo_titles(self.repos.iter());
        ui.list(ids.len())
            .fill()
            .estimated_row_height(56)
            .show(|ui, i| {
                let repo = &self.repos[ids[i]];
                let mut name_clicked = false;
                let (_, row) = ui
                    .column()
                    .w_fill()
                    .p(6)
                    .gap(4)
                    .hover(|s| s.bg(t.muted))
                    .children_with_response(|ui| {
                        ui.row().w_fill().gap(6).children(|ui| {
                            name_clicked = repo_title(
                                ui,
                                repo,
                                &titles,
                                Font::ui(12.).weight(cpui::FontWeight::SEMIBOLD),
                                t.foreground,
                            )
                            .clicked();
                            if let Some(status) = self.statuses.get(&repo.path) {
                                chip(ui, status_label(status), status_color(t, status));
                            }
                            ui.icon(IconName::ChevronRight).size(14);
                        });
                        if let Some(message) = self
                            .failures
                            .get(&repo.path)
                            .or_else(|| self.statuses.get(&repo.path).map(|s| &s.message))
                        {
                            ui.text(message)
                                .text_size(12)
                                .muted()
                                .line_clamp(3)
                                .w_fill();
                        }
                    });
                if row.clicked() || name_clicked {
                    chosen = Some(repo.clone());
                }
            });
        if let Some(repo) = chosen {
            self.select_repo(repo.path.clone());
            self.open(Dialog::Status(repo));
        }
    }

    fn preview_ui(&mut self, ui: &mut Ui<'_>, repo: &Repo, preview: Option<&SyncPreview>) {
        let Some(p) = preview else {
            if self.modal.error.is_empty() {
                waiting(ui, "正在检查本地状态…");
            } else if ui.button("重新检查").clicked() {
                self.sync_preview(repo);
            }
            return;
        };
        let t = ui.theme();
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().gap(8).children(|ui| {
                ui.text("预览只读取本地记录。真正同步时会先抓取，再检查能否继续。")
                    .muted();
                section(ui, "分支");
                ui.text(format!(
                    "{}  →  {}",
                    p.status.branch,
                    p.status.upstream.as_deref().unwrap_or("未设置上游")
                ))
                .mono()
                .selectable();
                if let Some(remote) = &p.remote {
                    ui.text(format!("远端  {remote}")).mono();
                }
                if !p.policy.is_empty() {
                    ui.text(&p.policy).font_medium();
                }
                for reason in &p.blockers {
                    ui.text(reason).text_color(t.danger).selectable();
                }
                section(ui, "同步计划");
                for (i, step) in p.steps.iter().enumerate() {
                    ui.row().w_fill().gap(6).children(|ui| {
                        ui.badge(i + 1).primary();
                        ui.text(step).w_fill();
                    });
                }
            });
        });
        if ui
            .button("同步此仓库")
            .primary()
            .icon(IconName::Sync)
            .w_fill()
            .disabled(
                !p.blockers.is_empty() || repo.sync_disabled || self.operation_pending(&repo.path),
            )
            .clicked()
        {
            self.modal.close();
            self.remote(repo.path.clone(), false, None, false);
        }
    }

    fn batch_ui(&mut self, ui: &mut Ui<'_>) {
        let Some(batch) = &self.batch else {
            return;
        };
        let t = ui.theme();
        let active = batch.running();
        let elapsed = batch.finished.unwrap_or_else(|| batch.started.elapsed());
        let fetching = batch.fetch;
        if active {
            ui.request_repaint_after(Duration::from_millis(300));
        }
        let progress = self.service.progress();
        let label = if fetching {
            "批量抓取"
        } else {
            "批量同步"
        };
        ui.row().w_fill().children(|ui| {
            ui.text(format!(
                "{label}   {} / {}",
                batch.completed(),
                batch.items.len()
            ))
            .font_semibold();
            ui.spacer();
            ui.text(format!("{:.1} 秒", elapsed.as_secs_f32()))
                .mono()
                .muted();
        });
        ui.progress(batch.completed() as f64 / batch.items.len() as f64)
            .w_fill();
        let titles = repo_titles(
            self.repos
                .iter()
                .chain(batch.items.iter().map(|item| &item.repo)),
        );
        ui.list(batch.items.len())
            .fill()
            .estimated_row_height(48)
            .show(|ui, i| {
                let item = &batch.items[i];
                let (label, color) = match item.outcome {
                    Outcome::Queued => ("排队中", t.muted_foreground),
                    Outcome::Running => ("进行中", t.accent),
                    Outcome::Success => ("完成", t.success),
                    Outcome::Paused => ("暂停", t.warning),
                    Outcome::Skipped => ("跳过", t.muted_foreground),
                    Outcome::Failed => ("失败", t.danger),
                };
                ui.column().w_fill().py(5).gap(3).children(|ui| {
                    ui.row().w_fill().gap(6).children(|ui| {
                        chip(ui, label, color);
                        repo_title(ui, &item.repo, &titles, Font::ui(12.), t.foreground);
                        if let Some(op) = progress.iter().find(|p| p.path == item.repo.path) {
                            ui.text(format!(
                                "{}  {:.1} 秒",
                                stage(&op.stage),
                                op.elapsed_ms as f32 / 1000.
                            ))
                            .muted()
                            .text_size(12);
                        } else if let Some(span) = item.elapsed {
                            ui.text(format!("{:.1} 秒", span.as_secs_f32()))
                                .text_size(12)
                                .muted();
                        }
                    });
                    if !item.message.is_empty() {
                        ui.text(&item.message)
                            .w_fill()
                            .muted()
                            .selectable()
                            .text_size(12);
                    }
                });
            });
        let retry = batch.retry();
        let can_stop = batch.items.iter().any(|i| i.outcome == Outcome::Queued);
        ui.row().w_fill().gap(6).justify_end().children(|ui| {
            if can_stop && ui.button("停止排队").clicked() {
                self.confirm(Confirm::Stop);
            }
            if !active && !retry.is_empty() && ui.button("重试失败项").clicked() {
                self.start_batch(retry, fetching);
            }
            if ui.button("收起").primary().clicked() {
                self.modal.close();
            }
        });
    }
}

fn choose_path(ui: &mut Ui<'_>, path: &mut String, key: &str, folder: bool, disabled: bool) {
    ui.row().w_fill().gap(6).children(|ui| {
        ui.text_input(path)
            .aria_label(if folder {
                "输入目录路径"
            } else {
                "输入程序路径"
            })
            .placeholder(if folder {
                "选择或输入目录路径"
            } else {
                "自动识别"
            })
            .clearable()
            .w_fill()
            .disabled(disabled);
        if ui
            .button("浏览")
            .icon(IconName::FolderOpen)
            .disabled(disabled)
            .clicked()
        {
            ui.show_file_dialog(
                key,
                if folder {
                    FileDialog::open_folder()
                } else {
                    FileDialog::open_file()
                },
            );
        }
    });
    if let Some(selected) = ui.file_dialog_result(key).and_then(|ps| ps.first()) {
        *path = selected.to_string_lossy().into_owned();
    }
}

fn check_repo(ui: &mut Ui<'_>, repo: &Repo, selected: &HashSet<String>, pending: bool) -> bool {
    let mut yes = selected.contains(&repo.path);
    ui.checkbox(&mut yes, "")
        .aria_label(&repo.name)
        .disabled(pending)
        .changed()
}

impl Settings {
    fn network_ui(&mut self, ui: &mut Ui<'_>, pending: bool) {
        section(ui, "连接方式");
        ui.segmented(&mut self.manual_proxy).children(|seg| {
            seg.item(false, "沿用 Git 配置").disabled(pending);
            seg.item(true, "手动代理").disabled(pending);
        });
        if self.manual_proxy {
            ui.text_input(&mut self.network.proxy)
                .aria_label("代理地址")
                .w_fill()
                .clearable()
                .disabled(pending)
                .placeholder("例如 http://127.0.0.1:7890");
            ui.text("支持 HTTP、HTTPS、SOCKS5 和 SOCKS5H。请勿填写账号或密码。")
                .text_size(12)
                .muted();
        } else {
            ui.text("使用 Git 配置及启动应用时的环境变量。").muted();
        }
        ui.separator();
        section(ui, "直连的域名和 IP");
        let mut removed = None;
        let mut hosts: Vec<_> = self
            .network
            .bypass
            .split(',')
            .filter(|h| !h.is_empty())
            .collect();
        if !hosts.is_empty() {
            ui.flow().w_fill().gap(4).children(|ui| {
                for (index, h) in hosts.iter().enumerate() {
                    if ui
                        .button(h)
                        .small()
                        .icon_end(IconName::Close)
                        .tooltip("取消该地址的直连")
                        .disabled(pending)
                        .clicked()
                    {
                        removed = Some(index);
                    }
                }
            });
        }
        let mut add = false;
        ui.row().w_fill().gap(6).children(|ui| {
            add = ui
                .text_input(&mut self.domain)
                .w_fill()
                .aria_label("添加直连域名")
                .placeholder("多个地址用逗号或空格分开")
                .disabled(pending)
                .response()
                .submitted();
            add |= ui
                .button("添加")
                .disabled(pending || self.domain.trim().is_empty())
                .clicked();
        });
        let codeup = ".devops.aliyuncs.com";
        let quick = !hosts.contains(&codeup)
            && ui
                .button("添加 Codeup 直连规则")
                .small()
                .icon(IconName::Plus)
                .disabled(pending)
                .clicked();
        if let Some(i) = removed {
            hosts.remove(i);
            self.network.bypass = hosts.join(",");
        }
        if quick || add {
            let mut next = self.network.clone();
            next.proxy.clear();
            next.bypass.push(',');
            next.bypass.push_str(&self.domain);
            if quick {
                next.bypass.push(',');
                next.bypass.push_str(codeup);
            }
            match next.validated() {
                Ok(n) => {
                    self.network.bypass = n.bypass;
                    self.domain.clear();
                }
                Err(e) => {
                    ui.toast(e.message).danger();
                }
            }
        }
        ui.separator();
        ui.checkbox(&mut self.network.fetch_tags, "抓取和同步时获取远端全部标签")
            .disabled(pending);
        ui.text("同名标签冲突会单独提示。关闭后已有标签会保留。设置仅影响 SourceNeo，不会改写全局 Git 配置。")
            .text_size(12).muted();
    }

    fn tools_ui(&mut self, ui: &mut Ui<'_>, pending: bool) {
        for (kind, label, path, options) in [
            (
                "terminal",
                "终端",
                &mut self.tools.terminal,
                self.suggestions.as_ref().map(|v| &v.terminals),
            ),
            (
                "editor",
                "编辑器",
                &mut self.tools.editor,
                self.suggestions.as_ref().map(|v| &v.editors),
            ),
        ] {
            section(ui, label);
            choose_path(ui, path, kind, false, pending);
            if let Some(options) = options {
                ui.flow().w_fill().gap(4).children(|ui| {
                    for item in options {
                        let text = if item.is_default {
                            format!("{} · 默认", item.name)
                        } else if item.installed {
                            format!("{} · 已安装", item.name)
                        } else {
                            item.name.clone()
                        };
                        if ui
                            .button(text)
                            .small()
                            .disabled(pending)
                            .aria_description(&item.path)
                            .clicked()
                        {
                            path.clone_from(&item.path);
                        }
                    }
                });
            }
        }
        ui.text("留空自动识别。也可以填写应用程序的绝对路径，macOS 支持 .app。")
            .text_size(12)
            .muted();
    }
}
