use super::*;
use cpui::{Context, Offscreen};
use std::process::Command;
use tempfile::TempDir;

struct WindowTest {
    app: Desktop,
    context: Context,
    target: Offscreen,
    _temp: TempDir,
}

impl WindowTest {
    fn new(width: f32, height: f32) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let service = Service::new(temp.path().join("repositories.json")).unwrap();
        let mut context = Context::new(Theme {
            motion: 0.,
            ..theme(false)
        });
        context.set_title_bar_insets(cpui::TitleBarInsets::new(76., 0., 28.));
        Self {
            app: Desktop::new(Arc::new(service), Preferences::default()),
            context,
            target: Offscreen::new(width, height, 1.).unwrap(),
            _temp: temp,
        }
    }

    fn frame(&mut self) {
        self.context.frame(&mut self.target, &mut self.app);
    }

    fn labels(&self) -> Vec<String> {
        self.context
            .accessibility()
            .nodes
            .into_iter()
            .filter_map(|(_, n)| n.label().map(str::to_string))
            .collect()
    }

    fn click(&mut self, label: &str) {
        self.click_offset(label, 0.);
    }

    fn click_offset(&mut self, label: &str, offset: f32) {
        let target = self
            .context
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, node)| node.label().is_some_and(|l| l.starts_with(label)))
            .unwrap_or_else(|| panic!("未找到控件 {label}，当前页面有 {:?}", self.labels()))
            .1
            .bounds()
            .unwrap();
        self.context.input.pointer = Some((
            ((target.x0 + target.x1) * 0.5) as f32 + offset,
            ((target.y0 + target.y1) * 0.5) as f32,
        ));
        self.context.input.down = true;
        self.context.input.pressed = true;
        self.frame();
        self.context.input.down = false;
        self.context.input.shift = false;
        self.context.input.released = true;
        self.frame();
        self.frame();
    }

    fn type_in(&mut self, label: &str, value: &str) {
        self.click(label);
        self.context.input.text.push_str(value);
        self.frame();
    }

    fn wait_for(&mut self, predicate: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        loop {
            self.frame();
            if predicate(self) {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "后台任务超时 {:?}",
                self.labels()
            );
            std::thread::sleep(Duration::from_millis(12));
        }
    }

    fn seed(&mut self) {
        let repo = self._temp.path().join("SourceNeo");
        fs::create_dir(&repo).unwrap();
        let git = |args: &[&str]| {
            let result = Command::new("git")
                .current_dir(&repo)
                .args([
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "user.name=Demo",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env(
                    "GIT_CONFIG_GLOBAL",
                    if cfg!(windows) { "NUL" } else { "/dev/null" },
                )
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        };
        git(&["init", "-b", "main"]);
        let original = "\
use std::time::Duration;

const LIMIT: usize = 100;
const TIMEOUT: u64 = 5;

fn load_page(offset: usize) {
    let limit = LIMIT;
    let count = offset + limit;
    let timeout = TIMEOUT;
    read_history(count, timeout);
}
";
        fs::write(repo.join("history.rs"), original).unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "读取提交历史"]);
        let content = original
            .replace("Duration;\n", "Duration;\nuse crate::git::read_page;\n")
            .replace("100;", "200;")
            .replace("= 5;", "= 15;")
            .replace("    let count = offset + limit;\n", "")
            .replace(
                "read_history(count, timeout);",
                "read_page(offset, limit, timeout);",
            );
        fs::write(repo.join("history.rs"), content).unwrap();
        fs::write(
            repo.join("pagination.rs"),
            "pub const PAGE_SIZE: usize = 100;\n",
        )
        .unwrap();
        git(&["add", "."]);
        git(&["commit", "-m", "按需加载历史，减少切换仓库时的等待"]);
        let path = self.app.service.add(repo.to_str().unwrap()).unwrap().path;
        self.app.update_repos(Some(path));
        self.wait_for(|d| {
            d.app.feed.count() == 2 && d.app.statuses.len() == 1 && d.app.tab_counts.is_some()
        });
    }

    fn remote_repo(&mut self) -> Repo {
        self.seed();
        let repo = self.app.selected_repo().unwrap().clone();
        let bare = self._temp.path().join("upstream.git");
        let path = bare.to_str().unwrap();
        git_in(&repo, &["init", "--bare", "-b", "main", path]);
        git_in(&repo, &["remote", "add", "origin", path]);
        git_in(&repo, &["branch", "feature/demo"]);
        git_in(&repo, &["push", "origin", "main", "feature/demo"]);
        repo
    }

    fn screenshot(&self, name: &str) {
        let frame = self.target.snapshot();
        let bytes: Vec<_> = frame
            .pixels
            .iter()
            .flat_map(|&pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8, 255])
            .collect();
        let bitmap = Bitmap::from_rgba(frame.width, frame.height, bytes).unwrap();
        let png = cpui::ClipboardImage::from_bitmap(&bitmap).unwrap();
        fs::create_dir_all("../artifacts/native").unwrap();
        fs::write(format!("../artifacts/native/{name}.png"), png.png()).unwrap();
    }
}

#[test]
fn opens_an_empty_window_and_dismisses_add_without_writing() {
    let mut d = WindowTest::new(900., 640.);
    d.frame();
    d.click("添加仓库");
    assert!(matches!(d.app.modal.dialog, Some(Dialog::Acquire(_))));
    d.context.input.push_key(Key::Escape);
    d.frame();
    assert!(!d.app.modal.open());
    assert!(d.app.service.list().is_empty());
}

#[test]
fn real_git_history_opens_an_aligned_patch_and_closes_it() {
    let mut d = WindowTest::new(1180., 820.);
    d.seed();
    d.click("按需加载历史");
    d.wait_for(|d| d.labels().iter().any(|l| l.contains("read_page(offset")));
    assert_eq!(d.app.feed.count(), 2);
    d.click_offset("显示或隐藏文件列表", 90.);
    d.context.input.push_key(Key::Escape);
    d.frame();
    assert!(d.app.viewer.is_some(), "第一次按 Esc 应只关掉提交详情");
    d.context.input.push_key(Key::Escape);
    d.frame();
    assert!(d.app.viewer.is_none());
    d.click("改动");
    assert_eq!(d.app.tab, Tab::Changes);
    d.click("提交历史");
    assert_eq!(d.app.tab, Tab::History);
    assert!(d.app.feed.cached());
}

#[test]
#[ignore = "本地查看界面，生成演示截图"]
fn render_desktop() {
    let mut d = WindowTest::new(1440., 900.);
    d.frame();
    d.screenshot("empty");
    d.seed();
    d.click("按需加载历史");
    d.wait_for(|d| d.labels().iter().any(|l| l.contains("read_page(offset")));
    let initial = d.app.statuses[&d.app.selected].clone();
    d.app.selected = "/Projects/SourceNeo".into();
    d.app.tab_counts = Some((2, 1));
    d.app.repos.clear();
    d.app.statuses.clear();
    d.app.next_refresh = Instant::now() + Duration::from_secs(3600);
    for (i, (name, branch, kind)) in [
        ("SourceNeo", "main", StatusKind::Synced),
        ("DesignKit", "feature/tokens", StatusKind::Ahead),
        ("ApiService", "develop", StatusKind::Behind),
        ("DesktopShell", "main", StatusKind::Synced),
        ("Documentation", "main", StatusKind::Attention),
        ("SyncWorker", "fix/worktrees", StatusKind::Diverged),
        ("SourceNeo-preview", "feature/layout", StatusKind::Synced),
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("/Projects/{name}");
        d.app.repos.push(Repo {
            path: path.clone(),
            name: name.into(),
            common_dir: if i == 6 {
                d.app.selected.clone()
            } else {
                path.clone()
            },
            pinned: i == 0 || i == 2,
            sync_disabled: i == 2,
        });
        let mut status = initial.clone();
        status.kind = kind;
        status.path = path.clone();
        status.ahead = if i == 1 || i == 5 { 2 } else { 0 };
        status.behind = if i == 2 || i == 5 { 5 } else { 0 };
        status.changed = if i == 4 { 3 } else { 0 };
        status.branch = branch.into();
        status.upstream = Some(format!("origin/{branch}"));
        status.message = "本地与已知远程一致".into();
        d.app.statuses.insert(path, status);
    }
    d.app.groups = vec![
        RepoGroup {
            name: "客户端".into(),
            paths: [0, 1, 3].map(|i| d.app.repos[i].path.clone()).to_vec(),
        },
        RepoGroup {
            name: "基础服务".into(),
            paths: [2, 5].map(|i| d.app.repos[i].path.clone()).to_vec(),
        },
    ];
    let hash = |n: usize| format!("{:08x}", (n as u32 + 1).wrapping_mul(0x7c689a73));
    let commits = [
        "按需加载历史，减少切换仓库时的等待",
        "合并分支 feature/worktree",
        "支持按工作树筛选仓库",
        "调整标签颜色和行间距",
        "保留分支切换前的滚动位置",
        "完善合并提交的比较逻辑",
        "增加工作区文件预览",
        "优化同步预览中的错误提示",
        "新增提交内容搜索",
        "记录批量操作进度",
        "支持克隆远程仓库",
        "显示真实提交拓扑",
        "修复未跟踪文件路径解析",
        "原子保存仓库配置",
        "添加终端与编辑器入口",
        "统一暗色模式的分隔线",
        "支持按组管理仓库",
        "初始化工作区",
    ];
    d.app.feed = Feed::default();
    d.app.feed.append(HistoryPage {
        snapshot: "demo".into(),
        has_more: false,
        shallow: false,
        commits: commits
            .iter()
            .enumerate()
            .map(|(i, subject)| Commit {
                hash: hash(i),
                subject: subject.to_string(),
                author: ["林夏", "Evan Wu", "沈青"][i % 3].into(),
                date: format!(
                    "2026-12-{:02}T14:{:02}:26+08:00",
                    12 - i / 3,
                    55 - (i % 3) * 17
                ),
                refs: match i {
                    0 => vec![
                        "refs/heads/main".into(),
                        "refs/remotes/origin/main".into(),
                        "HEAD".into(),
                    ],
                    2 => vec!["refs/heads/feature/worktree".into()],
                    5 => vec!["refs/tags/v0.1.4".into()],
                    _ => vec![],
                },
                parents: match i {
                    1 => vec![hash(3), hash(2)],
                    2 => vec![hash(4)],
                    3 | 4 => vec![hash(5)],
                    17 => vec![],
                    _ => vec![hash(i + 1)],
                },
            })
            .collect(),
    });
    let mut viewer = d.app.viewer.take().unwrap();
    if let Source::Commit(c) = &mut viewer.source {
        c.hash = hash(0);
    }
    d.context.input.pointer = None;
    d.frame();
    d.screenshot("overview");
    d.app.viewer = Some(viewer);
    d.frame();
    d.screenshot("diff");
    d.click_offset("显示或隐藏文件列表", 90.);
    d.screenshot("commit-info");
    d.context.input.push_key(Key::Escape);
    d.frame();
    assert!(d.app.viewer.is_some());
    d.context.input.pointer = None;
    d.app.prefs.split = false;
    d.frame();
    d.screenshot("unified");
    d.app.prefs.split = true;
    d.context.set_theme(Theme {
        motion: 0.,
        ..theme(true)
    });
    d.frame();
    d.screenshot("dark");
    d.app.settings();
    d.frame();
    d.screenshot("settings");
    d.app.modal.close();
    d.target = Offscreen::new(760., 580., 1.).unwrap();
    d.frame();
    d.screenshot("compact");
    d.target = Offscreen::new(1320., 840., 1.).unwrap();
    d.context.set_theme(Theme {
        motion: 0.,
        ..theme(false)
    });
    d.app.viewer = None;
    let items = d
        .app
        .repos
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, repo)| {
            use operations::{Item, Outcome};
            let (outcome, message) = match i {
                2 => (Outcome::Skipped, "已禁止同步，仍可抓取"),
                4 => (Outcome::Paused, "有 3 项未提交改动，请先处理本地文件。"),
                5 => (Outcome::Paused, "分支已分叉，当前配置只允许快进。"),
                _ => (Outcome::Success, "本地与已知远程一致"),
            };
            Item {
                repo,
                outcome,
                message: message.into(),
                elapsed: (i != 2).then(|| Duration::from_millis(536 + 90 * i as u64)),
            }
        })
        .collect();
    d.app.batch = Some(Batch {
        fetch: false,
        started: Instant::now(),
        items,
        finished: Some(Duration::from_millis(2200)),
    });
    d.app.open(Dialog::Batch);
    d.frame();
    d.screenshot("batch");
    d.app.modal.close();
    d.app.prefs.sidebar = 260.;
    d.app.repos[2].name = "很长的中文仓库名称-LongRepositoryName".into();
    d.app.selected = d.app.repos[2].path.clone();
    let status = d.app.statuses.get_mut(&d.app.selected).unwrap();
    status.branch = "feature/特别长的分支名称/compact-view".into();
    status.message = "有远程提交可快进拉取".into();
    status.behind = 128;
    status.changed = 17;
    d.target = Offscreen::new(930., 610., 1.).unwrap();
    d.frame();
    d.screenshot("narrow-sidebar");
    d.target = Offscreen::new(760., 580., 1.).unwrap();
    d.frame();
    d.screenshot("stacked");
}

#[test]
fn viewing_a_file_then_switching_back_keeps_history_and_ignores_late_work() {
    let mut d = WindowTest::new(1200., 825.);
    d.seed();
    d.click("按需加载历史");
    d.wait_for(|d| d.labels().iter().any(|l| l.contains("read_page(offset")));
    d.click("统一");
    assert!(!d.app.prefs.split);
    assert!(
        !d.labels().iter().any(|text| text == "水平滚动"),
        "短代码切到统一视图后应能完整显示"
    );
    d.click("并排");
    assert!(d.app.prefs.split);
    d.click("pagination.rs");
    d.wait_for(|d| d.labels().iter().any(|l| l.contains("PAGE_SIZE")));
    d.click("history.rs");
    d.wait_for(|d| d.labels().iter().any(|l| l == "展开未修改的代码"));
    d.click("展开未修改的代码");
    d.wait_for(|d| d.labels().iter().any(|l| l.contains("read_page(offset")));
    d.click("展开或还原差异视图");
    assert!(d.app.viewer.as_ref().unwrap().full);
    d.context.input.push_key(Key::Escape);
    d.frame();
    d.frame();
    assert!(d.app.viewer.is_none());
    d.click("按需加载历史");
    d.app.show_tab(Tab::Worktrees);
    d.wait_for(|d| !d.app.lists.loading);
    assert!(d.app.viewer.is_none());
    assert_eq!(d.app.lists.worktrees.len(), 1);
    d.app.show_tab(Tab::History);
    assert_eq!(d.app.feed.count(), 2);
}

#[test]
fn paging_after_an_expired_snapshot_rebuilds_both_pages_without_duplicates() {
    let mut d = WindowTest::new(1060., 720.);
    d.seed();
    let mut import = Command::new("git")
        .args(["fast-import", "--quiet"])
        .current_dir(&d.app.selected)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = import.stdin.take().unwrap();
    for i in 0..100 {
        writeln!(input, "commit refs/heads/main\ncommitter Demo <demo@example.test> 1700000{i:03} +0000\ndata 3\n{i:03}").unwrap();
        if i == 0 {
            writeln!(input, "from refs/heads/main^0").unwrap();
        }
        writeln!(input).unwrap();
    }
    drop(input);
    assert!(import.wait().unwrap().success());
    d.app.load_tab();
    d.wait_for(|d| d.app.feed.count() == 100);
    // Discard the snapshot ID without waiting ten minutes for Git's page token.
    d.app.feed.invalidate();
    d.app.history_request(true, true);
    d.wait_for(|d| !d.app.feed.loading);
    assert!(d.app.feed.cached(), "{:?}", d.labels());
    assert_eq!(d.app.feed.count(), 102);
}

#[test]
fn switching_branches_from_another_tab_refreshes_the_history() {
    let mut d = WindowTest::new(1060., 720.);
    d.seed();
    let repo = d.app.selected_repo().unwrap().clone();
    d.app.show_tab(Tab::Stash);
    d.app.feed.scroll = 2100.;
    d.app.branches(&repo);
    d.wait_for(|d| !d.app.modal.pending);
    let Some(Dialog::Branches { name, list, .. }) = &mut d.app.modal.dialog else {
        panic!()
    };
    assert!(list
        .iter()
        .any(|branch| branch.current && branch.name == "main"));
    *name = "native-test".into();
    d.frame();
    d.click("创建并切换");
    d.wait_for(|d| d.app.busy.is_empty());
    assert!(d.app.modal.dialog.is_none(), "{}", d.app.modal.error);
    assert!(!d.app.feed.cached());
    assert_eq!(d.app.feed.scroll, 0.);
    assert_eq!(d.app.feed.count(), 0);
    d.app.show_tab(Tab::History);
    d.wait_for(|d| d.app.feed.cached());
    assert_eq!(d.app.statuses[&repo.path].branch, "native-test");
    d.app.confirm(dialogs::Confirm::RemoveRepo(repo.clone()));
    d.frame();
    d.click("取消");
    assert_eq!(d.app.service.list().len(), 1);
    assert!(Path::new(&repo.path).join("history.rs").is_file());
}

fn git_in(repo: &Repo, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(&repo.path)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn remote_branch_deletion_needs_confirmation_and_keeps_the_local_branch() {
    let mut d = WindowTest::new(1060., 720.);
    let repo = d.remote_repo();
    let delete = "删除远端分支 origin/feature/demo";
    let remote_head = || git_in(&repo, &["ls-remote", "origin", "refs/heads/feature/demo"]);
    let deny_deletes = |value: &str| {
        git_in(
            &repo,
            &[
                "-C",
                "../upstream.git",
                "config",
                "receive.denyDeletes",
                value,
            ],
        );
    };
    let initial = remote_head();
    assert!(!initial.is_empty());
    d.app.branches(&repo);
    d.wait_for(|d| !d.app.modal.pending);
    d.click(delete);
    let prompt = d
        .context
        .accessibility()
        .nodes
        .iter()
        .filter_map(|(_, n)| n.value())
        .collect::<Vec<_>>()
        .join("\n");
    for text in [
        "「origin」",
        "「feature/demo」",
        &repo.path,
        short(&initial),
    ] {
        assert!(prompt.contains(text), "{prompt}");
    }
    d.click("取消");
    d.wait_for(|d| !d.app.modal.pending);
    assert_eq!(remote_head(), initial);

    d.click(delete);
    deny_deletes("true");
    d.click("确认删除远端分支");
    d.wait_for(|d| !d.app.modal.pending && d.app.busy.is_empty());
    assert!(!d.app.modal.error.is_empty());
    assert!(matches!(d.app.modal.dialog, Some(Dialog::Branches { .. })));
    assert_eq!(remote_head(), initial);

    deny_deletes("false");
    d.click(delete);
    d.click("确认删除远端分支");
    d.wait_for(|d| !d.app.modal.pending && d.app.busy.is_empty());
    assert!(d.app.modal.error.is_empty(), "{}", d.app.modal.error);
    assert!(remote_head().is_empty());
    assert!(d.labels().iter().any(|s| s == "删除本地分支 feature/demo"));
    assert!(!d.labels().iter().any(|s| s == delete));
}

#[test]
fn single_and_batch_fetch_refresh_an_open_branch_list_without_losing_input() {
    let mut d = WindowTest::new(1060., 720.);
    let repo = d.remote_repo();
    for batch in [false, true] {
        if batch {
            git_in(&repo, &["push", "origin", "feature/demo"]);
        }
        git_in(
            &repo,
            &[
                "-C",
                "../upstream.git",
                "update-ref",
                "-d",
                "refs/heads/feature/demo",
            ],
        );
        d.app.branches(&repo);
        d.wait_for(|d| !d.app.modal.pending);
        let Some(Dialog::Branches {
            list, search, name, ..
        }) = &mut d.app.modal.dialog
        else {
            panic!()
        };
        assert!(list.iter().any(|b| b.name == "origin/feature/demo"));
        *search = "feature".into();
        *name = "my-draft".into();
        d.app.remote(repo.path.clone(), true, None, batch);
        d.wait_for(|d| d.app.busy.is_empty() && !d.app.modal.pending);
        let Some(Dialog::Branches {
            list, search, name, ..
        }) = &d.app.modal.dialog
        else {
            panic!()
        };
        assert_eq!(search, "feature");
        assert_eq!(name, "my-draft");
        assert!(list.iter().any(|b| b.name == "feature/demo"));
        assert!(!list.iter().any(|b| b.name == "origin/feature/demo"));
    }
}

#[test]
fn working_diff_expands_just_the_clicked_gap_and_keeps_other_gaps_closed() {
    let mut d = WindowTest::new(1190., 800.);
    d.seed();
    let path = Path::new(&d.app.selected);
    let file = path.join("history.rs");
    let before = (1..=55).map(|n| format!("line {n}\n")).collect::<String>();
    fs::write(&file, &before).unwrap();
    assert!(Command::new("git")
        .current_dir(path)
        .args([
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "user.name=Demo",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-qm",
            "test folds",
            "--",
            "history.rs"
        ])
        .status()
        .unwrap()
        .success());
    fs::write(
        &file,
        before
            .replace("line 6", "edit 6")
            .replace("line 28", "edit 28"),
    )
    .unwrap();
    d.click("改动");
    let has = |d: &WindowTest, name: &str| d.labels().iter().any(|l| l == name);
    d.wait_for(|d| has(d, "展开 13 行未修改的代码"));
    assert!(has(&d, "展开 1 行未修改的代码"));
    assert!(!has(&d, "line 16"));
    d.click("展开 13 行");
    d.wait_for(|d| has(d, "line 16"));
    assert!(has(&d, "展开 1 行未修改的代码"));
    assert!(!has(&d, "line 1"));
    d.click("折叠 13 行");
    assert!(!has(&d, "line 16"));
    d.click("展开 1 行");
    assert!(has(&d, "line 1"));
    d.click("折叠 1 行");
    assert!(!has(&d, "line 1"));
    d.click("展开未修改的代码");
    d.click("下一处改动");
    d.wait_for(|d| has(d, "edit 28"));
    d.click("上一处改动");
    d.wait_for(|d| has(d, "edit 6"));
    d.click("折叠未修改的代码");
    d.wait_for(|d| has(d, "展开 13 行未修改的代码"));
    assert!(!has(&d, "line 16"));
}

#[test]
fn working_diff_renders_the_file_as_typed_and_does_not_change_the_index() {
    let mut d = WindowTest::new(1060., 720.);
    d.seed();
    let root = PathBuf::from(&d.app.selected);
    let index = fs::read(root.join(".git/index")).unwrap();
    fs::write(
        root.join("临时.txt"),
        format!("+literal\n@@ -1 +1 @@\n{}", "长".repeat(256)),
    )
    .unwrap();
    d.click("改动");
    d.wait_for(|d| d.labels().iter().any(|l| l == "+literal"));
    assert!(d.labels().iter().any(|l| l == "复制预览"));
    assert!(d.labels().iter().any(|l| l == "水平滚动"));
    assert!(!d.labels().iter().any(|l| l == "差异视图"));
    assert_eq!(index, fs::read(root.join(".git/index")).unwrap());
    d.click("提交历史");
    assert!(d.app.feed.cached());
    assert!(d.app.viewer.is_none());
}

#[test]
fn disabled_and_duplicate_targets_are_never_dispatched() {
    let mut d = WindowTest::new(850., 620.);
    d.seed();
    let repo = d
        .app
        .service
        .update_repo_flags(
            &d.app.selected,
            RepoFlagsPatch {
                pinned: Some(true),
                sync_disabled: Some(true),
            },
        )
        .unwrap();
    d.app.update_repos(None);
    d.app.start_batch(vec![repo.clone(), repo], false);
    let batch = d.app.batch.as_ref().unwrap();
    assert!(!batch.running());
    assert_eq!(batch.items.len(), 1);
    assert_eq!(batch.items[0].outcome, operations::Outcome::Skipped);
    assert!(batch.retry().is_empty());
    assert!(d.app.busy.is_empty());
    assert!(batch.items[0].message.contains("禁止同步"));
    d.frame();
    assert!(d.labels().iter().any(|l| l == "收起"));
}

#[test]
fn network_preferences_survive_switching_settings_tabs_and_reopening() {
    let mut d = WindowTest::new(1020., 720.);
    d.frame();
    d.click("设置");
    d.click("网络与标签");
    d.click("添加 Codeup 直连规则");
    d.click("抓取和同步时获取远端全部标签");
    d.click("外部工具");
    d.click("保存设置");
    d.wait_for(|d| !d.app.modal.open());
    let service = Service::new(d._temp.path().join("repositories.json")).unwrap();
    let network = service.network_settings();
    assert_eq!(network.bypass, ".devops.aliyuncs.com");
    assert!(!network.fetch_tags);
    assert!(network.proxy.is_empty());
}

#[test]
fn quick_shift_selections_use_the_modifier_at_press_time_without_switching_history() {
    let mut d = WindowTest::new(1090., 775.);
    d.seed();
    let root = d.app.selected.clone();
    for name in ["Second", "Third"] {
        d.app.repos.push(Repo {
            path: name.to_owned(),
            name: name.to_owned(),
            common_dir: name.to_owned(),
            pinned: false,
            sync_disabled: false,
        });
    }
    d.app.next_refresh = Instant::now() + Duration::from_secs(600);
    d.frame();
    d.click("SourceNeo 未设上游");
    d.context.input.shift = true;
    d.click("Third 读取中");
    assert_eq!(d.app.selected, root);
    assert_eq!(d.app.checked.len(), 3);
    d.context.input.push_key(Key::Space);
    d.context
        .input
        .shortcuts
        .push(Shortcut::new(Key::Space).shift());
    d.frame();
    assert!(d.app.checked.is_empty());
    assert_eq!(d.app.selected, root);
}

#[test]
fn importing_a_scan_retries_only_the_repository_that_failed() {
    let mut d = WindowTest::new(1060., 720.);
    let root = d._temp.path().to_owned();
    for name in ["one", "two"] {
        let status = Command::new("git")
            .args(["init", "-q", "-b", "main", name])
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(status.success());
    }
    d.app.open(Dialog::acquire(1));
    d.frame();
    d.type_in("输入目录路径", root.to_str().unwrap());
    d.click("扫描仓库");
    d.wait_for(|d| !d.app.modal.pending);
    fs::rename(root.join("two"), root.join("offline")).unwrap();
    d.click("添加选中的 2");
    d.wait_for(|d| !d.app.modal.pending);
    assert_eq!(d.app.repos.len(), 1);
    assert!(d.app.modal.error.contains("two"));
    d.click("全选");
    fs::rename(root.join("offline"), root.join("two")).unwrap();
    d.click("添加选中的 1");
    d.wait_for(|d| !d.app.modal.pending);
    assert_eq!(d.app.repos.len(), 2);
    assert!(!d.app.modal.open());
}

#[test]
fn cancelling_a_queued_clone_never_creates_a_directory() {
    use std::sync::Barrier;
    let mut d = WindowTest::new(1060., 720.);
    let root = d._temp.path().to_owned();
    d.app.open(Dialog::acquire(2));
    d.frame();
    d.type_in("输入远程地址", "https://127.0.0.1:1/queued.git");
    d.type_in("输入目录路径", root.to_str().unwrap());
    let gate = Arc::new(Barrier::new(5));
    for _ in 0..4 {
        let gate = gate.clone();
        d.app.jobs.run(
            move |_| {
                gate.wait();
                Ok(())
            },
            |_, _| {},
        );
    }
    d.click("克隆并打开");
    assert!(d.app.modal.pending);
    d.click("取消克隆");
    gate.wait();
    d.wait_for(|d| !d.app.modal.pending);
    assert!(
        d.app.modal.error.contains("已取消"),
        "{}",
        d.app.modal.error
    );
    assert!(!root.join("queued").exists());
    assert!(d.app.service.list().is_empty());
    assert_eq!(d.app.writing, 0);
}

#[test]
fn editing_the_history_query_immediately_hides_previous_results() {
    let mut d = WindowTest::new(1060., 720.);
    d.seed();
    d.type_in("搜索提交历史", "按需");
    assert_eq!(d.app.feed.count(), 0);
    assert!(!d.app.feed.cached());
    d.wait_for(|d| d.app.feed.cached());
    assert_eq!(d.app.feed.count(), 1);
    assert!(d.labels().iter().any(|s| s.starts_with("按需加载历史")));
}

#[test]
fn an_earlier_group_change_preserves_a_newly_opened_form() {
    let mut d = WindowTest::new(1060., 720.);
    d.app.edit_group(GroupEdit::Create {
        name: "已有分组".into(),
    });
    d.app.open(Dialog::Groups {
        name: "正在输入".into(),
        old: None,
    });
    d.wait_for(|d| d.app.writing == 0);
    assert_eq!(d.app.groups[0].name, "已有分组");
    assert!(matches!(&d.app.modal.dialog, Some(Dialog::Groups { name, .. }) if name == "正在输入"));
}

#[test]
fn a_repository_that_returns_after_a_status_error_reloads_its_history() {
    let mut d = WindowTest::new(1060., 720.);
    d.seed();
    let path = d.app.selected.clone();
    let offline = d._temp.path().join("offline");
    fs::rename(&path, &offline).unwrap();
    d.app.queue_status(&path);
    d.wait_for(|d| d.app.failures.contains_key(&path));
    assert!(Command::new("git")
        .args(["branch", "earlier", "HEAD^"])
        .current_dir(&offline)
        .status()
        .unwrap()
        .success());
    assert!(Command::new("git")
        .args(["switch", "-q", "earlier"])
        .current_dir(&offline)
        .status()
        .unwrap()
        .success());
    fs::rename(&offline, &path).unwrap();
    d.app.queue_status(&path);
    d.wait_for(|d| d.app.statuses.contains_key(&path) && d.app.feed.cached());
    assert_eq!(d.app.statuses[&path].branch, "earlier");
    assert_eq!(d.app.feed.count(), 1);
}

#[test]
fn unreadable_layout_does_not_block_startup_or_hide_a_broken_repository_list() {
    let config = tempfile::tempdir().unwrap();
    let dir = config.path();
    let first_run = Desktop::load(dir).unwrap();
    assert!(first_run.notice.is_none());
    let layout = dir.join("desktop.json");
    fs::write(&layout, b"{").unwrap();
    let restored = Desktop::load(dir).unwrap();
    assert!(matches!(restored.notice, Some((msg, true)) if msg.contains("窗口设置")));
    assert_eq!(restored.prefs.size, Preferences::default().size);
    assert_eq!(fs::read(&layout).unwrap(), b"{");
    let repos = dir.join("repositories.json");
    fs::write(&repos, b"invalid").unwrap();
    assert!(matches!(Desktop::load(dir), Err(e) if e.kind == "config"));
    assert_eq!(fs::read(&repos).unwrap(), b"invalid");
}

#[test]
fn tabs_count_worktrees_and_stashes_and_search_focuses_from_another_tab() {
    let mut d = WindowTest::new(1180., 770.);
    d.seed();
    let path = d.app.selected.clone();
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(&path)
            .args([
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "user.name=Demo",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    let linked = d._temp.path().join("linked");
    git(&["worktree", "add", "--detach", linked.to_str().unwrap()]);
    fs::write(Path::new(&path).join("history.rs"), "for stash\n").unwrap();
    git(&["stash", "push", "-m", "stash item"]);
    d.app.reload();
    d.wait_for(|d| d.app.tab_counts == Some((2, 1)) && d.app.feed.cached());
    d.click("Worktree 2");
    d.wait_for(|d| !d.app.lists.loading);
    assert_eq!(d.app.lists.worktrees.len(), 2);
    d.click("Stash 1");
    d.wait_for(|d| !d.app.lists.loading);
    assert_eq!(d.app.lists.stashes.len(), 1);
    d.context.input.shortcuts.push(Shortcut::command('f'));
    d.frame();
    assert_eq!(d.app.tab, Tab::History);
    d.context.input.text.push_str("按需");
    d.frame();
    d.wait_for(|d| d.app.feed.cached());
    assert_eq!(d.app.feed.count(), 1);
}

#[test]
fn repository_menu_follows_pin_changes_and_can_focus_search() {
    let mut d = WindowTest::new(1180., 770.);
    d.seed();
    let path = d.app.selected.clone();
    d.click("更多");
    d.click("置顶仓库");
    d.wait_for(|d| d.app.busy.is_empty());
    assert!(d.app.selected_repo().unwrap().pinned);
    d.click("更多");
    d.click("取消置顶");
    d.wait_for(|d| d.app.busy.is_empty());
    assert!(!d.app.service.list()[0].pinned);
    assert_eq!(d.app.selected, path);
    d.app.show_tab(Tab::Stash);
    d.frame();
    d.click("更多");
    d.click("搜索提交");
    assert_eq!(d.app.tab, Tab::History);
    d.context.input.text.push_str("按需");
    d.frame();
    d.wait_for(|d| d.app.feed.cached());
    assert_eq!(d.app.feed.count(), 1);
}

#[test]
fn compact_rows_keep_their_height_with_long_names_and_a_narrow_sidebar() {
    let mut d = WindowTest::new(940., 640.);
    d.app.prefs.sidebar = 260.;
    d.seed();
    d.app.repos[0].name = "很长的仓库名称-LongRepositoryName".into();
    let status = d.app.statuses.get_mut(&d.app.selected).unwrap();
    status.branch = "feature/特别长的分支名称/compact-view".into();
    d.frame();
    let height = |prefix: &str| {
        let bounds = d
            .context
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, node)| node.label().is_some_and(|s| s.starts_with(prefix)))
            .unwrap()
            .1
            .bounds()
            .unwrap();
        bounds.y1 - bounds.y0
    };
    assert_eq!(height("很长的仓库名称-LongRepositoryName 未设上游"), 30.);
    assert_eq!(height("按需加载历史"), 32.);
    d.click("按需加载历史");
    d.wait_for(|d| d.labels().iter().any(|l| l.contains("read_page(offset")));
}
