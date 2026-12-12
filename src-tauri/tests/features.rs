use sourceneo_lib::{
    acquisition,
    model::{GroupEdit, HistoryQuery, RemoteBranch, Repo},
    service::Service,
    tools::{self, ToolSettings},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=Feature Test",
            "-c",
            "user.email=feature@example.test",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(path)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{:?}: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}
fn repo(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    fs::create_dir_all(&path).unwrap();
    git(&path, &["init", "-b", "main"]);
    fs::write(path.join("file.txt"), "base\n").unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-m", "initial"]);
    path
}
fn query(field: &str, text: &str) -> HistoryQuery {
    HistoryQuery {
        field: field.into(),
        text: text.into(),
    }
}

#[test]
fn history_filters_literal_paths_and_directory_fragments_across_branches() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    for (file, subject) in [
        ("src/App.tsx", "app"),
        ("README.md", "readme"),
        ("src/hooks/deep/中文 文件.txt", "deep"),
        ("src/hooks-extra/name[x].txt", "brackets"),
        ("src/hooks-extra/namex.txt", "other"),
    ] {
        let file = path.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, subject).unwrap();
        git(&path, &["add", "--", file.to_str().unwrap()]);
        git(&path, &["commit", "-m", subject]);
    }
    #[cfg(unix)]
    {
        fs::write(path.join("star*?.txt"), "literal").unwrap();
        git(&path, &["--literal-pathspecs", "add", "--", "star*?.txt"]);
        git(&path, &["commit", "-m", "literal"]);
    }
    git(&path, &["switch", "-c", "other-branch"]);
    fs::write(path.join("README.md"), "other branch").unwrap();
    git(&path, &["commit", "-am", "branch"]);
    git(&path, &["switch", "main"]);

    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let search = |all, text| {
        service
            .history_page(&repo.path, all, None, 0, query("file", text))
            .unwrap()
            .commits
            .into_iter()
            .map(|c| c.subject)
            .collect::<Vec<_>>()
    };
    assert_eq!(search(false, " ./src\\APP.tsx "), ["app"]);
    assert_eq!(search(false, "App.tsx"), ["app"]);
    assert_eq!(search(false, "/README.md"), ["readme"]);
    assert_eq!(search(false, "中文 文件"), ["deep"]);
    assert_eq!(search(false, "src/hooks"), ["other", "brackets", "deep"]);
    assert_eq!(search(false, "name[x]"), ["brackets"]);
    assert_eq!(search(false, "name["), ["brackets"]);
    assert_eq!(search(false, "].txt"), ["brackets"]);
    #[cfg(unix)]
    assert_eq!(search(false, "star*?.txt"), ["literal"]);
    assert!(search(false, ":(exclude)README.md").is_empty());
    assert_eq!(search(true, "readme"), ["branch", "readme"]);
    for text in ["   ", " /./ ", "././"] {
        assert_eq!(
            service
                .history_page(&repo.path, false, None, 0, query("file", text))
                .unwrap_err()
                .kind,
            "query"
        );
    }
}

#[test]
fn file_history_pages_keep_their_query_and_pinned_refs() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    let initial = git(&path, &["rev-parse", "HEAD"]);
    let original_tree = git(&path, &["rev-parse", "HEAD^{tree}"]);
    fs::write(path.join("file.txt"), "changed").unwrap();
    git(&path, &["add", "file.txt"]);
    let changed_tree = git(&path, &["write-tree"]);
    let mut head = initial.clone();
    for i in 0..100 {
        let tree = if i % 2 == 0 {
            &changed_tree
        } else {
            &original_tree
        };
        head = git(
            &path,
            &["commit-tree", tree, "-p", &head, "-m", "file change"],
        );
    }
    git(&path, &["update-ref", "refs/heads/main", &head]);
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let page = service
        .history_page(&repo.path, false, None, 0, query("file", "FILE.TXT"))
        .unwrap();
    assert_eq!(page.commits.len(), 100);
    assert!(page.has_more);
    assert_eq!(page.commits[0].hash, head);
    let extra = git(
        &path,
        &[
            "commit-tree",
            &changed_tree,
            "-p",
            &head,
            "-m",
            "after snapshot",
        ],
    );
    git(&path, &["update-ref", "refs/heads/main", &extra]);
    let next = service
        .history_page(
            &repo.path,
            true,
            Some(&page.snapshot),
            100,
            query("file", "missing"),
        )
        .unwrap();
    assert!(!next.has_more);
    assert_eq!(next.commits.len(), 1);
    assert_eq!(next.commits[0].hash, initial);
    assert_eq!(
        service
            .history_page(
                &repo.path,
                false,
                Some(&page.snapshot),
                5000,
                HistoryQuery::default()
            )
            .unwrap_err()
            .kind,
        "limit"
    );
}

#[test]
fn branch_deletion_protects_current_remote_and_unmerged_branches() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    git(&path, &["branch", "merged"]);
    git(
        &path,
        &["update-ref", "refs/remotes/origin/remote-only", "HEAD"],
    );
    git(&path, &["switch", "-c", "unmerged"]);
    fs::write(path.join("file.txt"), "diverged").unwrap();
    git(&path, &["commit", "-am", "divergent work"]);
    git(&path, &["switch", "main"]);
    let linked = temp.path().join("linked");
    git(
        &path,
        &[
            "worktree",
            "add",
            "-b",
            "checked-out",
            linked.to_str().unwrap(),
        ],
    );
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let delete = |name, force| service.delete_branch(&repo.path, name, force);
    for name in [
        "",
        "-D",
        "HEAD",
        "invalid name",
        "branch..oops",
        "origin/remote-only",
    ] {
        assert_eq!(delete(name, true).unwrap_err().kind, "branch");
    }
    assert!(delete("main", true)
        .unwrap_err()
        .message
        .contains("当前所在分支"));
    assert_eq!(delete("checked-out", true).unwrap_err().kind, "worktree");
    assert_eq!(delete("unmerged", false).unwrap_err().kind, "unmerged");
    let lock = path.join(".git/packed-refs.lock");
    fs::write(&lock, "").unwrap();
    assert_eq!(delete("merged", false).unwrap_err().kind, "busy");
    fs::remove_file(lock).unwrap();
    delete("unmerged", true).unwrap();
    delete("merged", false).unwrap();
    let branches = service.branches(&repo.path).unwrap();
    assert!(branches
        .iter()
        .any(|branch| branch.remote && branch.name == "origin/remote-only"));
    assert!(branches
        .iter()
        .all(|branch| !matches!(branch.name.as_str(), "merged" | "unmerged")));
    assert!(service
        .logs()
        .iter()
        .any(|log| log.level == "success" && log.message.contains("merged")));
}

fn remote_branch_fixture(root: &Path) -> (Service, Repo, PathBuf, RemoteBranch) {
    let local = repo(root, "local");
    let remote = root.join("origin.git");
    git(&local, &["branch", "feature/review"]);
    git(&local, &["tag", "feature/review"]);
    git(&local, &["clone", "--bare", ".", remote.to_str().unwrap()]);
    git(
        &local,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&local, &["fetch", "origin"]);
    let service = Service::new(root.join("repositories.json")).unwrap();
    let repo = service.add(local.to_str().unwrap()).unwrap();
    let target = service
        .branches(&repo.path)
        .unwrap()
        .into_iter()
        .find(|b| b.reference == "refs/remotes/origin/feature/review")
        .unwrap()
        .target
        .unwrap();
    assert_eq!(target.remote, "origin");
    assert_eq!(target.branch, "feature/review");
    assert_eq!(target.oid, git(&local, &["rev-parse", "HEAD"]));
    (service, repo, remote, target)
}

#[test]
fn remote_branch_deletion_only_removes_the_selected_branch_and_tracking_ref() {
    let temp = TempDir::new().unwrap();
    let (service, repo, remote, target) = remote_branch_fixture(temp.path());
    let local = Path::new(&repo.path);
    let other = temp.path().join("other.git");
    git(local, &["clone", "--bare", ".", other.to_str().unwrap()]);
    git(local, &["remote", "add", "other", other.to_str().unwrap()]);
    git(local, &["fetch", "other"]);

    service.delete_remote_branch(&repo.path, &target).unwrap();
    assert!(git(&remote, &["branch", "--list", "feature/review"]).is_empty());
    assert!(service
        .branches(&repo.path)
        .unwrap()
        .iter()
        .all(|b| b.reference != "refs/remotes/origin/feature/review"));
    for (path, reference) in [
        (local, "refs/heads/feature/review"),
        (local, "refs/tags/feature/review"),
        (local, "refs/remotes/other/feature/review"),
        (other.as_path(), "refs/heads/feature/review"),
        (remote.as_path(), "refs/tags/feature/review"),
        (remote.as_path(), "refs/heads/main"),
    ] {
        assert_eq!(git(path, &["rev-parse", reference]), target.oid);
    }
}

#[test]
fn remote_branch_deletion_rechecks_the_remote_and_rejects_multiple_destinations() {
    let temp = TempDir::new().unwrap();
    let (service, repo, remote, target) = remote_branch_fixture(temp.path());
    let local = Path::new(&repo.path);
    let other = temp.path().join("other.git");
    git(local, &["clone", "--bare", ".", other.to_str().unwrap()]);
    git(
        local,
        &["remote", "set-url", "origin", other.to_str().unwrap()],
    );
    let err = service
        .delete_remote_branch(&repo.path, &target)
        .unwrap_err();
    assert_eq!(err.kind, "changed");
    git(
        local,
        &[
            "remote",
            "set-url",
            "--add",
            "origin",
            remote.to_str().unwrap(),
        ],
    );
    let branch = service
        .branches(&repo.path)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "origin/feature/review")
        .unwrap();
    assert!(branch.target.is_none());
    for server in [&remote, &other] {
        assert_eq!(
            git(server, &["rev-parse", "refs/heads/feature/review"]),
            target.oid
        );
    }
}

#[test]
fn remote_branch_deletion_requires_an_unambiguous_tracking_ref() {
    let temp = TempDir::new().unwrap();
    let (service, repo, remote, target) = remote_branch_fixture(temp.path());
    let local = Path::new(&repo.path);
    git(
        local,
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/*:refs/heads/*",
        ],
    );
    assert!(service.delete_remote_branch(&repo.path, &target).is_err());
    assert_eq!(
        git(local, &["rev-parse", "refs/heads/feature/review"]),
        target.oid
    );
    git(
        local,
        &[
            "config",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/heads/feature/*:refs/remotes/team/*",
        ],
    );
    git(local, &["fetch", "origin"]);
    let alias = service
        .branches(&repo.path)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "team/review")
        .unwrap()
        .target
        .unwrap();
    assert_eq!(alias.branch, "feature/review");
    assert_eq!(alias.remote, "origin");
    git(local, &["remote", "add", "team", remote.to_str().unwrap()]);
    assert!(service.delete_remote_branch(&repo.path, &alias).is_err());
    assert_eq!(
        git(&remote, &["rev-parse", "refs/heads/feature/review"]),
        target.oid
    );
}

#[test]
fn remote_branch_deletion_does_not_discard_a_commit_pushed_after_confirmation() {
    let temp = TempDir::new().unwrap();
    let (service, repo, remote, target) = remote_branch_fixture(temp.path());
    // A different client advances the branch without updating our tracking ref.
    let tip = git(
        &remote,
        &[
            "commit-tree",
            "HEAD^{tree}",
            "-p",
            &target.oid,
            "-m",
            "new work",
        ],
    );
    let reference = "refs/heads/feature/review";
    git(&remote, &["update-ref", reference, &tip]);
    let err = service
        .delete_remote_branch(&repo.path, &target)
        .unwrap_err();
    assert!(
        ["抓取", "刷新", "更新", "变化", "变更"]
            .iter()
            .any(|hint| err.message.contains(*hint)),
        "{}",
        err.message
    );
    assert_eq!(git(&remote, &["rev-parse", reference]), tip);
}

#[test]
fn remote_branch_deletion_keeps_tracking_ref_when_server_rejects_it() {
    let temp = TempDir::new().unwrap();
    let (service, repo, remote, target) = remote_branch_fixture(temp.path());
    git(&remote, &["config", "receive.denyDeletes", "true"]);
    let err = service
        .delete_remote_branch(&repo.path, &target)
        .unwrap_err();
    assert!(
        ["拒绝", "保护", "权限", "禁止", "不允许"]
            .iter()
            .any(|hint| err.message.contains(*hint)),
        "{}",
        err.message
    );
    assert_eq!(
        git(&remote, &["rev-parse", "refs/heads/feature/review"]),
        target.oid
    );
    assert_eq!(
        git(
            Path::new(&repo.path),
            &["rev-parse", "refs/remotes/origin/feature/review"]
        ),
        target.oid
    );
}

#[test]
fn worktree_removal_protects_active_trees_and_updates_saved_repositories() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    let linked = temp.path().join("中文 worktree");
    let detached = temp.path().join("detached");
    let missing = temp.path().join("missing");
    for (flag, name, target) in [
        ("-b", "linked", &linked),
        ("--detach", "HEAD", &detached),
        ("-b", "missing", &missing),
    ] {
        let args = if flag == "-b" {
            vec!["worktree", "add", flag, name, target.to_str().unwrap()]
        } else {
            vec!["worktree", "add", flag, target.to_str().unwrap(), name]
        };
        git(&path, &args);
    }
    fs::remove_dir_all(&missing).unwrap();

    let config = temp.path().join("repositories.json");
    let service = Service::new(config.clone()).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let saved_link = service.add(linked.to_str().unwrap()).unwrap();
    service
        .edit_groups(GroupEdit::Create {
            name: "group".into(),
        })
        .unwrap();
    service
        .edit_groups(GroupEdit::Move {
            paths: vec![repo.path.clone(), saved_link.path.clone()],
            group: Some("group".into()),
        })
        .unwrap();
    drop(service);
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    saved["fetched"][&saved_link.path] = 123.into();
    saved["fetched"][&repo.common_dir] = 456.into();
    fs::write(&config, serde_json::to_vec(&saved).unwrap()).unwrap();
    let service = Service::new(config.clone()).unwrap();

    let trees = service.repo_worktrees(&saved_link.path).unwrap();
    assert!(trees[0].main && !trees[0].current && !trees[0].bare);
    assert_eq!(trees[0].branch.as_deref(), Some("main"));
    assert_eq!(trees[0].head, git(&path, &["rev-parse", "HEAD"]));
    assert!(trees
        .iter()
        .any(|tree| tree.current && tree.branch.as_deref() == Some("linked")));
    assert!(trees
        .iter()
        .any(|tree| tree.detached && tree.branch.is_none()));
    assert!(trees
        .iter()
        .any(|tree| tree.prunable && tree.prune_reason.is_some()));
    let main_error = service
        .remove_worktree(&saved_link.path, &repo.path, true)
        .unwrap_err();
    assert!(main_error.message.contains("主工作树"));
    let current_error = service
        .remove_worktree(&saved_link.path, &saved_link.path, true)
        .unwrap_err();
    assert!(current_error.message.contains("当前"));
    assert_eq!(
        service
            .remove_worktree(&repo.path, temp.path().to_str().unwrap(), true)
            .unwrap_err()
            .kind,
        "worktree"
    );
    fs::write(linked.join("untracked.txt"), "dirty").unwrap();
    assert_eq!(
        service
            .remove_worktree(&repo.path, &saved_link.path, false)
            .unwrap_err()
            .kind,
        "dirty"
    );
    assert_eq!(service.list().len(), 2);
    git(
        &path,
        &[
            "worktree",
            "lock",
            "--reason",
            "中文 锁定原因",
            linked.to_str().unwrap(),
        ],
    );
    let trees = service.repo_worktrees(&repo.path).unwrap();
    assert!(trees
        .iter()
        .any(|tree| tree.locked && tree.lock_reason.as_deref() == Some("中文 锁定原因")));
    assert_eq!(
        service
            .remove_worktree(&repo.path, &saved_link.path, false)
            .unwrap_err()
            .kind,
        "locked"
    );
    service
        .remove_worktree(&repo.path, linked.to_str().unwrap(), true)
        .unwrap();
    assert!(!linked.exists());
    let reloaded = Service::new(config.clone()).unwrap();
    assert_eq!(reloaded.list().len(), 1);
    assert_eq!(reloaded.groups()[0].paths, std::slice::from_ref(&repo.path));
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(config).unwrap()).unwrap();
    assert!(saved["fetched"].get(&saved_link.path).is_none());
    assert_eq!(saved["fetched"][&repo.common_dir], 456);
    service
        .remove_worktree(&repo.path, missing.to_str().unwrap(), false)
        .unwrap();
    service
        .remove_worktree(&repo.path, detached.to_str().unwrap(), false)
        .unwrap();
    assert_eq!(service.repo_worktrees(&repo.path).unwrap().len(), 1);
    assert!(service
        .logs()
        .iter()
        .any(|log| log.level == "success" && log.message.contains("中文 worktree")));
}

#[test]
fn worktree_list_recognizes_a_bare_main_repository() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    let bare = temp.path().join("bare.git");
    let linked = temp.path().join("linked");
    git(&path, &["clone", "--bare", ".", bare.to_str().unwrap()]);
    git(
        &bare,
        &[
            "worktree",
            "add",
            "--detach",
            linked.to_str().unwrap(),
            "main",
        ],
    );
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(linked.to_str().unwrap()).unwrap();
    let trees = service.repo_worktrees(&repo.path).unwrap();
    assert_eq!(trees.len(), 2);
    assert!(trees[0].main && trees[0].bare && trees[0].branch.is_none());
    assert!(trees[1].current && trees[1].detached);
}

#[test]
fn stash_lists_and_previews_changes_and_rejects_stale_deletions() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    assert!(service.repo_stashes(&repo.path).unwrap().is_empty());
    fs::write(path.join("file.txt"), "only tracked\n").unwrap();
    git(&path, &["stash", "push"]);
    let first = service.repo_stashes(&repo.path).unwrap().remove(0);
    assert_eq!(first.reference, "stash@{0}");
    assert_eq!(first.branch, "main");
    assert!(first.message.ends_with("initial"));
    assert_eq!(
        service.stash_changes(&repo.path, &first.reference).unwrap()[0].status,
        "M"
    );
    assert!(service
        .stash_diff(&repo.path, &first.reference, "file.txt")
        .unwrap()
        .contains("+only tracked"));

    fs::write(path.join("file.txt"), "mixed modified\n").unwrap();
    fs::write(path.join("added.txt"), "new staged file\n").unwrap();
    git(&path, &["add", "added.txt"]);
    let untracked = "中文 [note].txt";
    fs::write(
        path.join(untracked),
        format!("secret=supersecret\n{}", "long file\n".repeat(2100)),
    )
    .unwrap();
    git(
        &path,
        &["stash", "push", "-u", "-m", "中文说明 token=hiddentoken"],
    );
    let entries = service.repo_stashes(&repo.path).unwrap();
    let newest = &entries[0];
    assert_eq!(newest.branch, "main");
    assert_eq!(newest.hash, git(&path, &["rev-parse", "refs/stash"]));
    assert_eq!(newest.message, "中文说明 token=[redacted]");
    assert!(newest.date.contains('T'));
    assert_eq!(entries[1].hash, first.hash);
    assert_eq!(
        service
            .stash_changes_at(&repo.path, &first.reference, Some(&first.hash))
            .unwrap_err()
            .kind,
        "stash"
    );
    assert_eq!(
        service
            .stash_diff_at(&repo.path, &first.reference, "file.txt", Some(&first.hash))
            .unwrap_err()
            .kind,
        "stash"
    );
    assert!(service
        .stash_diff_at(
            &repo.path,
            &newest.reference,
            "file.txt",
            Some(&newest.hash)
        )
        .unwrap()
        .contains("+mixed modified"));
    let files = service
        .stash_changes(&repo.path, &newest.reference)
        .unwrap();
    assert_eq!(files.len(), 3);
    for (file, status, expected) in [
        ("file.txt", "M", "+mixed modified"),
        ("added.txt", "A", "+new staged file"),
        (untracked, "A", "+secret=[redacted]"),
    ] {
        assert!(files.iter().any(|f| f.path == file && f.status == status));
        let diff = service
            .stash_diff(&repo.path, &newest.reference, file)
            .unwrap();
        assert!(diff.contains(expected), "{diff}");
        if file == untracked {
            assert!(diff.contains("预览已截断"));
            assert!(!diff.contains("supersecret"));
        }
    }
    assert_eq!(
        service
            .stash_diff(&repo.path, &newest.reference, "")
            .unwrap_err()
            .kind,
        "path"
    );
    assert_eq!(
        service
            .stash_diff(&repo.path, &newest.reference, ":(glob)*")
            .unwrap_err()
            .kind,
        "path"
    );
    for invalid in [
        "HEAD",
        "--all",
        "stash@{}",
        "stash@{-1}",
        "stash@{１２}",
        "stash@{0}^{commit}",
    ] {
        assert_eq!(
            service.stash_changes(&repo.path, invalid).unwrap_err().kind,
            "stash"
        );
        assert_eq!(
            service
                .stash_diff(&repo.path, invalid, "file.txt")
                .unwrap_err()
                .kind,
            "stash"
        );
        assert_eq!(
            service
                .drop_stash(&repo.path, invalid, &first.hash)
                .unwrap_err()
                .kind,
            "stash"
        );
    }
    assert!(service
        .drop_stash(&repo.path, &first.reference, &first.hash)
        .unwrap_err()
        .message
        .contains("列表已变化"));
    assert_eq!(service.repo_stashes(&repo.path).unwrap().len(), 2);
    service
        .drop_stash(
            &repo.path,
            &newest.reference,
            &format!(" {}\n", newest.hash),
        )
        .unwrap();
    assert_eq!(
        service.repo_stashes(&repo.path).unwrap()[0].hash,
        first.hash
    );
    service
        .drop_stash(&repo.path, "stash@{0}", &first.hash)
        .unwrap();
    assert!(service.repo_stashes(&repo.path).unwrap().is_empty());
    // An unqualified stash@{0} can resolve to a local branch called stash.
    git(&path, &["branch", "stash"]);
    let branch = git(&path, &["rev-parse", "refs/heads/stash"]);
    assert!(service.stash_changes(&repo.path, "stash@{0}").is_err());
    assert_eq!(
        service
            .drop_stash(&repo.path, "stash@{0}", &branch)
            .unwrap_err()
            .kind,
        "stash",
    );
    assert!(service
        .logs()
        .iter()
        .any(|log| log.level == "success" && log.message.contains("stash@{0}")));
}

#[test]
fn stash_renames_preserve_both_paths_and_custom_reflog_subjects() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    git(&path, &["mv", "file.txt", "新 文件.txt"]);
    let oid = git(&path, &["stash", "create"]);
    git(
        &path,
        &["stash", "store", "-m", "custom reflog subject", &oid],
    );
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let entry = service.repo_stashes(&repo.path).unwrap().remove(0);
    assert_eq!(entry.branch, "");
    assert_eq!(entry.message, "custom reflog subject");
    let files = service.stash_changes(&repo.path, &entry.reference).unwrap();
    assert_eq!(files[0].status, "R100");
    assert_eq!(files[0].old_path.as_deref(), Some("file.txt"));
    assert_eq!(files[0].path, "新 文件.txt");
    let diff = service
        .stash_diff(&repo.path, &entry.reference, &files[0].path)
        .unwrap();
    assert!(diff.contains("rename from file.txt"));
    assert!(diff.contains("rename to 新 文件.txt"));
}

#[test]
fn stash_previews_renames_across_trees_and_recreated_paths_once() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    fs::rename(path.join("file.txt"), path.join("renamed.txt")).unwrap();
    git(&path, &["stash", "push", "-u"]);
    git(&path, &["rm", "--cached", "file.txt"]);
    fs::write(path.join("file.txt"), "recreated\n").unwrap();
    git(&path, &["stash", "push", "-u"]);
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let recreated = service.stash_changes(&repo.path, "stash@{0}").unwrap();
    assert_eq!(recreated.len(), 1);
    assert_eq!(recreated[0].path, "file.txt");
    let diff = service
        .stash_diff(&repo.path, "stash@{0}", "file.txt")
        .unwrap();
    assert!(diff.contains("-base") && diff.contains("+recreated"));
    let renamed = service.stash_changes(&repo.path, "stash@{1}").unwrap();
    let file = renamed
        .iter()
        .find(|file| file.path == "renamed.txt")
        .unwrap();
    let diff = service
        .stash_diff(&repo.path, "stash@{1}", &file.path)
        .unwrap();
    assert!(diff.contains("+base"));
    if file.status.starts_with('R') {
        assert_eq!(file.old_path.as_deref(), Some("file.txt"));
        assert!(diff.contains("-base"));
    }
}

#[test]
fn tool_suggestions_match_automatic_editor_plan_for_a_real_repository() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "中文 repo");
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let suggestions = tools::suggestions(cfg!(windows));
    let editor = suggestions.editors.iter().find(|editor| editor.installed);
    let plan = tools::plan(
        &repo.path,
        "editor",
        &ToolSettings::default(),
        cfg!(windows),
    );
    if let Some(editor) = editor {
        let plan = plan.unwrap();
        assert_eq!(plan.executable, Path::new(&editor.path));
        assert_eq!(plan.cwd, Path::new(&repo.path));
        assert_eq!(plan.args.last(), Some(&repo.path));
        assert_eq!(plan.args.len(), if editor.name == "Winc" { 1 } else { 2 });
    } else {
        assert!(plan.unwrap_err().message.contains("Winc"));
    }
}

#[test]
fn history_pages_pin_refs_and_search_unloaded_commits() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    let tree = git(&path, &["rev-parse", "HEAD^{tree}"]);
    let first = git(&path, &["rev-parse", "HEAD"]);
    let mut head = first.clone();
    for i in 0..120 {
        head = git(
            &path,
            &[
                "commit-tree",
                &tree,
                "-p",
                &head,
                "-m",
                &format!("page {i}"),
            ],
        );
    }
    git(&path, &["update-ref", "refs/heads/main", &head]);
    let service = Service::new(temp.path().join("config/repositories.json")).unwrap();
    let repo = service.add(path.to_str().unwrap()).unwrap();
    let page = service
        .history_page(&repo.path, false, None, 0, HistoryQuery::default())
        .unwrap();
    assert!(service
        .history_page(
            &repo.path,
            false,
            Some(&page.snapshot),
            5000,
            HistoryQuery::default()
        )
        .is_err());
    assert_eq!(page.commits.len(), 100);
    assert!(page.has_more);
    let new_head = git(
        &path,
        &[
            "commit-tree",
            &tree,
            "-p",
            &head,
            "-m",
            "new after snapshot",
        ],
    );
    git(&path, &["update-ref", "refs/heads/main", &new_head]);
    let second = service
        .history_page(
            &repo.path,
            false,
            Some(&page.snapshot),
            100,
            HistoryQuery::default(),
        )
        .unwrap();
    assert_eq!(second.commits.len(), 21);
    assert!(!second.has_more);
    assert!(!second
        .commits
        .iter()
        .any(|c| page.commits.iter().any(|p| p.hash == c.hash)));
    assert_eq!(second.commits.last().unwrap().hash, first);
    let search = service
        .history_page(&repo.path, true, None, 0, query("message", "initial"))
        .unwrap();
    assert_eq!(search.commits[0].hash, first);
    assert_eq!(
        service
            .history_page(&repo.path, true, None, 0, query("sha", &first[..10]))
            .unwrap()
            .commits
            .len(),
        1
    );
    assert!(service
        .history_page(&repo.path, true, None, 0, query("sha", "--all"))
        .is_err());
    assert!(service
        .history_page(
            &repo.path,
            true,
            Some("unknown"),
            0,
            HistoryQuery::default()
        )
        .is_err());
    let other = service.add(repo_fn(temp.path()).to_str().unwrap()).unwrap();
    assert!(service
        .history_page(
            &other.path,
            true,
            Some(&page.snapshot),
            0,
            HistoryQuery::default()
        )
        .is_err());
}
fn repo_fn(root: &Path) -> PathBuf {
    repo(root, "other")
}

#[test]
fn scan_skips_dependencies_and_links_and_honors_depth() {
    let temp = TempDir::new().unwrap();
    let a = repo(temp.path(), "a");
    repo(temp.path(), "nested/b");
    repo(temp.path(), "node_modules/hidden");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&a, temp.path().join("alias")).unwrap();
    git(
        &a,
        &[
            "worktree",
            "add",
            "-b",
            "feature",
            temp.path().join("worktree").to_str().unwrap(),
        ],
    );
    let scan = acquisition::scan(temp.path().to_str().unwrap(), 1).unwrap();
    assert_eq!(scan.repos.len(), 2);
    assert_eq!(
        acquisition::scan(temp.path().to_str().unwrap(), 2)
            .unwrap()
            .repos
            .len(),
        3
    );
    assert!(acquisition::scan(temp.path().to_str().unwrap(), 7).is_err());
}

#[test]
fn clone_validation_never_overwrites_and_rejects_local_or_credential_urls() {
    let temp = TempDir::new().unwrap();
    let parent = temp.path().to_str().unwrap();
    for url in [
        "https://example.test/team/repo.git",
        "git@example.test:team/repo.git",
        "ssh://git@example.test:2222/repo",
        "ssh://example.test:2222/repo",
    ] {
        assert_eq!(
            acquisition::clone_target(url, parent, "new").unwrap(),
            dunce::canonicalize(temp.path()).unwrap().join("new")
        );
    }
    for url in [
        "/tmp/local",
        "file:///tmp/repo",
        "ext::echo unsafe",
        "--upload-pack=bad",
        "https://token@example.test/repo",
        "https://example.test/repo?token=secret",
    ] {
        assert!(
            acquisition::clone_target(url, parent, "new").is_err(),
            "{url}"
        );
    }
    for name in ["../escape", ".", "..", "a/b", "a\\b", ""] {
        assert!(acquisition::clone_target("https://example.test/repo", parent, name).is_err());
    }
    fs::create_dir(temp.path().join("existing")).unwrap();
    assert!(acquisition::clone_target("https://example.test/repo", parent, "existing").is_err());
}

#[test]
fn preview_and_comparison_are_read_only_and_logs_survive_restart() {
    let temp = TempDir::new().unwrap();
    let path = repo(temp.path(), "repo");
    let config = temp.path().join("config/repositories.json");
    let service = Service::new(config.clone()).unwrap();
    let r = service.add(path.to_str().unwrap()).unwrap();
    assert!(!service.preview(&r.path).unwrap().blockers.is_empty());
    git(
        &path,
        &["remote", "add", "origin", "https://example.test/repo"],
    );
    git(&path, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(&path, &["branch", "--set-upstream-to=origin/main"]);
    git(&path, &["config", "pull.rebase", "true"]);
    fs::write(path.join("file.txt"), "local\n").unwrap();
    git(&path, &["commit", "-am", "local"]);
    let head = git(&path, &["rev-parse", "HEAD"]);
    let preview = service.preview(&r.path).unwrap();
    assert!(preview.blockers.is_empty());
    assert_eq!(preview.status.ahead, 1);
    assert!(preview.policy.contains("rebase"));
    let compare = service.compare(&r.path).unwrap();
    assert_eq!(compare.local.commits.len(), 1);
    assert!(compare.remote.commits.is_empty());
    assert_eq!(compare.files[0].path, "file.txt");
    assert!(service
        .compare_diff(&r.path, &compare.head, &compare.target, "file.txt")
        .unwrap()
        .contains("+local"));
    assert!(service
        .compare_diff(&r.path, &compare.head, &compare.target, "../outside")
        .is_err());
    fs::write(path.join("dirty"), "keep").unwrap();
    assert!(!service.preview(&r.path).unwrap().blockers.is_empty());
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), head);
    assert!(!path.join(".git/sourceneo.lock").exists());
    let logs = service.logs();
    assert!(!logs.is_empty());
    drop(service);
    let restarted = Service::new(config).unwrap();
    assert_eq!(restarted.logs().len(), logs.len());
}

#[cfg(unix)]
#[test]
fn clone_over_local_ssh_adapter_adds_repo_and_preserves_failed_destination() {
    if let Some(root) = std::env::var_os("SOURCENEO_CLONE_TEST_ROOT") {
        let root = PathBuf::from(root);
        let service = Service::new(root.join("config/repositories.json")).unwrap();
        let cloned = service
            .clone_repo("git@example.test:source", root.to_str().unwrap(), "clone")
            .unwrap();
        assert!(Path::new(&cloned.path).join("file.txt").exists());
        assert_eq!(service.list().len(), 1);
        assert!(service
            .clone_repo("git@example.test:source", root.to_str().unwrap(), "clone")
            .is_err());
        assert!(service
            .clone_repo("git@example.test:fail", root.to_str().unwrap(), "failed")
            .is_err());
        assert!(root.join("failed").is_dir());
        assert_eq!(service.list().len(), 1);
        assert!(service.progress().is_empty());
        std::thread::scope(|scope| {
            let handle = scope.spawn(|| {
                service.clone_with_id(
                    "cancel-test",
                    "git@example.test:slow",
                    root.to_str().unwrap(),
                    "cancelled",
                )
            });
            for _ in 0..200 {
                if service
                    .progress()
                    .iter()
                    .any(|p| p.path.ends_with("cancelled"))
                {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let started = std::time::Instant::now();
            service.cancel_clone("cancel-test").unwrap();
            let error = handle.join().unwrap().unwrap_err();
            assert_eq!(error.kind, "cancelled");
            assert!(started.elapsed().as_secs() < 2);
            assert!(root.join("cancelled").is_dir());
        });
        assert_eq!(service.list().len(), 1);
        assert!(service.progress().is_empty());
        assert!(service
            .logs()
            .iter()
            .any(|l| l.operation.as_deref() == Some("克隆") && l.elapsed_ms.is_some()));
        return;
    }
    let temp = TempDir::new().unwrap();
    let source = repo(temp.path(), "source");
    let script = temp.path().join("ssh-test.sh");
    fs::write(&script, "#!/bin/sh\ncase \"$*\" in *fail*) exit 1;; *slow*) sleep 5;; esac\nexec git-upload-pack \"$SOURCENEO_CLONE_TEST_SOURCE\"\n").unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "clone_over_local_ssh_adapter_adds_repo_and_preserves_failed_destination",
            "--nocapture",
        ])
        .env("SOURCENEO_CLONE_TEST_ROOT", temp.path())
        .env("SOURCENEO_CLONE_TEST_SOURCE", source)
        .env("GIT_SSH_COMMAND", format!("sh '{}'", script.display()))
        .env("GIT_SSH_VARIANT", "ssh")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
