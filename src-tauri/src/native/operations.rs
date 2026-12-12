use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Queued,
    Running,
    Success,
    Paused,
    Failed,
    Skipped,
}

pub struct Item {
    pub repo: Repo,
    pub outcome: Outcome,
    pub message: String,
    pub elapsed: Option<Duration>,
}

pub struct Batch {
    pub fetch: bool,
    pub items: Vec<Item>,
    pub started: Instant,
    pub finished: Option<Duration>,
}

impl Batch {
    pub fn running(&self) -> bool {
        self.finished.is_none()
    }

    pub fn stop(&mut self) {
        for item in self
            .items
            .iter_mut()
            .filter(|i| i.outcome == Outcome::Queued)
        {
            item.outcome = Outcome::Skipped;
            item.message = "已停止排队".into();
        }
    }

    pub fn completed(&self) -> usize {
        self.items
            .iter()
            .filter(|i| !matches!(i.outcome, Outcome::Queued | Outcome::Running))
            .count()
    }

    pub fn retry(&self) -> Vec<Repo> {
        self.items
            .iter()
            .filter(|i| i.outcome == Outcome::Failed)
            .map(|i| i.repo.clone())
            .collect()
    }
}

pub fn stage(s: &str) -> &str {
    match s {
        "checking" => "检查仓库",
        "fetching" => "抓取远端",
        "integrating" => "整合分支",
        "pushing" => "推送提交",
        "cloning" => "克隆中",
        _ => s,
    }
}

impl Desktop {
    pub fn operation_pending(&self, path: &str) -> bool {
        self.busy.contains(path)
            || self.batch.as_ref().is_some_and(|batch| {
                batch.running()
                    && batch
                        .items
                        .iter()
                        .any(|i| i.repo.path == path && i.outcome == Outcome::Queued)
            })
    }

    pub fn refresh(&mut self, force: bool) {
        let now = Instant::now();
        self.next_refresh = now + Duration::from_secs(10);
        for repo in &self.repos {
            let path = &repo.path;
            if self.busy.contains(path)
                || (!force && self.refreshing.contains(path))
                || self.status_queue.contains(path)
            {
                continue;
            }
            let due = self.schedule.get(path).is_none_or(|(last, stable)| {
                let delay = if *path == self.selected {
                    10
                } else {
                    15 << (*stable).min(3)
                };
                now.duration_since(*last) >= Duration::from_secs(delay)
            });
            if force || due {
                if *path == self.selected {
                    self.status_queue.push_front(path.clone());
                } else {
                    self.status_queue.push_back(path.clone());
                }
            }
        }
    }

    pub fn queue_status(&mut self, path: &str) {
        self.status_queue.retain(|p| p != path);
        self.status_queue.push_front(path.to_owned());
    }

    pub fn pump_status(&mut self) {
        while self.refreshing.len() < 3 {
            let Some(path) = self.status_queue.pop_front() else {
                break;
            };
            if self.busy.contains(&path) || !self.repos.iter().any(|r| r.path == path) {
                continue;
            }
            if !self.refreshing.insert(path.clone()) {
                self.status_queue.push_back(path);
                break;
            }
            let key = path.clone();
            self.jobs.run(
                move |s| s.status(&key),
                move |app, res| {
                    app.refreshing.remove(&path);
                    if !app.repos.iter().any(|r| r.path == path) || app.busy.contains(&path) {
                        return;
                    }
                    match res {
                        Ok(status) => {
                            let previous = app.statuses.insert(path.clone(), status);
                            let s = &app.statuses[&path];
                            let stable = previous.as_ref().is_some_and(|old| {
                                old.head == s.head
                                    && old.branch == s.branch
                                    && old.kind == s.kind
                                    && old.changed == s.changed
                                    && old.ahead == s.ahead
                                    && old.behind == s.behind
                                    && old.upstream == s.upstream
                                    && old.message == s.message
                            });
                            let rounds = if stable {
                                app.schedule.get(&path).map_or(0, |(_, v)| (v + 1).min(3))
                            } else {
                                0
                            };
                            app.schedule.insert(path.clone(), (Instant::now(), rounds));
                            let recovered = app.failures.remove(&path).is_some();
                            if recovered || (!stable && previous.is_some()) {
                                app.feeds.retain(|(p, _)| p != &path);
                                if path == app.selected {
                                    let branch_changed =
                                        previous.as_ref().is_some_and(|old| old.branch != s.branch);
                                    let refs_changed = branch_changed
                                        || previous.as_ref().is_some_and(|old| {
                                            old.head != s.head
                                                || old.upstream != s.upstream
                                                || old.behind != s.behind
                                        });
                                    if branch_changed || recovered {
                                        app.feed = Feed::default();
                                        app.load_tab_counts();
                                    } else if refs_changed && app.tab != Tab::History {
                                        app.feed.invalidate();
                                    }
                                    if recovered
                                        || (refs_changed
                                            && matches!(app.tab, Tab::History | Tab::Compare))
                                        || app.tab == Tab::Changes
                                    {
                                        app.load_tab();
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            app.statuses.remove(&path);
                            app.schedule.remove(&path);
                            app.failures.insert(path, e.message);
                        }
                    }
                },
            );
        }
    }

    pub fn reload(&mut self) {
        self.refresh(true);
        self.feeds.clear();
        self.feed.invalidate();
        if !self.selected.is_empty() {
            self.load_tab();
            self.load_tab_counts();
        }
    }

    pub fn after_operation(&mut self, path: &str) {
        let Some(repo) = self.repos.iter().find(|r| r.path == path) else {
            return;
        };
        let affected: Vec<_> = self
            .repos
            .iter()
            .filter(|r| r.common_dir == repo.common_dir)
            .map(|r| r.path.clone())
            .collect();
        self.feeds.retain(|(p, _)| !affected.contains(p));
        for path in &affected {
            self.queue_status(path);
        }
        if affected.contains(&self.selected) {
            self.feed.invalidate();
            self.load_tab();
            self.load_tab_counts();
        }
    }

    pub fn start_batch(&mut self, targets: Vec<Repo>, fetch: bool) {
        if self.batch.as_ref().is_some_and(Batch::running) || targets.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let items = targets
            .into_iter()
            .filter(|r| seen.insert(r.path.clone()))
            .map(|repo| {
                let message = if self.busy.contains(&repo.path) {
                    "仓库正在操作"
                } else if !fetch && repo.sync_disabled {
                    "已禁止同步，仍可抓取"
                } else {
                    ""
                };
                let outcome = if message.is_empty() {
                    Outcome::Queued
                } else {
                    Outcome::Skipped
                };
                Item {
                    repo,
                    outcome,
                    message: message.into(),
                    elapsed: None,
                }
            })
            .collect();
        self.batch = Some(Batch {
            fetch,
            items,
            started: Instant::now(),
            finished: None,
        });
        self.open(Dialog::Batch);
        self.pump_batch();
    }

    pub fn pump_batch(&mut self) {
        let Some(batch) = &mut self.batch else {
            return;
        };
        if !batch.running() {
            return;
        }
        let mut running = batch
            .items
            .iter()
            .filter(|i| i.outcome == Outcome::Running)
            .count();
        let mut dispatch = Vec::new();
        for item in batch
            .items
            .iter_mut()
            .filter(|i| i.outcome == Outcome::Queued)
        {
            if running >= 3 {
                break;
            }
            let path = &item.repo.path;
            let current = self.repos.iter().find(|r| r.path == *path);
            if current.is_none()
                || self.busy.contains(path)
                || (!batch.fetch && current.is_some_and(|r| r.sync_disabled))
            {
                item.outcome = Outcome::Skipped;
                item.message = if current.is_none() {
                    "仓库已移除"
                } else if self.busy.contains(path) {
                    "仓库正在操作"
                } else {
                    "已禁止同步"
                }
                .into();
                continue;
            }
            item.outcome = Outcome::Running;
            dispatch.push(path.clone());
            running += 1;
        }
        let fetch = batch.fetch;
        if running == 0 {
            batch.finished = Some(batch.started.elapsed());
            if batch.items.iter().all(|i| i.outcome == Outcome::Success) {
                if matches!(self.modal.dialog, Some(Dialog::Batch)) {
                    self.modal.close();
                }
                self.notice(if fetch {
                    "全部抓取完成"
                } else {
                    "全部同步完成"
                });
            }
        }
        for path in dispatch {
            self.remote(path, fetch, None, true);
        }
    }

    pub fn remote(&mut self, path: String, fetch: bool, remote: Option<String>, batch_op: bool) {
        if (!batch_op && self.operation_pending(&path)) || !self.busy.insert(path.clone()) {
            return;
        }
        let key = path.clone();
        let start = Instant::now();
        self.jobs.run(
            move |service| {
                if fetch {
                    service.fetch(&key, remote.as_deref())
                } else {
                    service.sync(&key)
                }
            },
            move |app, result| {
                app.busy.remove(&path);
                let (outcome, message) = match result {
                    Ok(status) => {
                        let outcome = if fetch || status.kind == StatusKind::Synced {
                            Outcome::Success
                        } else {
                            Outcome::Paused
                        };
                        let message = status.message.clone();
                        app.failures.remove(&path);
                        app.statuses.insert(path.clone(), status);
                        (outcome, message)
                    }
                    Err(e) => (Outcome::Failed, e.message),
                };
                if batch_op {
                    if let Some(item) = app
                        .batch
                        .as_mut()
                        .and_then(|b| b.items.iter_mut().find(|i| i.repo.path == path))
                    {
                        item.outcome = outcome;
                        item.message = message;
                        item.elapsed = Some(start.elapsed());
                    }
                } else if outcome != Outcome::Success {
                    app.error(message);
                } else {
                    app.notice(message);
                }
                if let Some(Dialog::Branches { repo, .. }) = &app.modal.dialog {
                    if app
                        .repos
                        .iter()
                        .any(|r| r.path == path && r.common_dir == repo.common_dir)
                    {
                        app.reload_branches(repo.path.clone());
                    }
                }
                app.after_operation(&path);
            },
        );
    }
}

#[test]
fn stopping_a_batch_skips_only_queued_repositories_and_retry_selects_failures() {
    let mut batch = Batch {
        fetch: true,
        started: Instant::now(),
        finished: None,
        items: [
            Outcome::Success,
            Outcome::Paused,
            Outcome::Running,
            Outcome::Queued,
            Outcome::Failed,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, outcome)| Item {
            repo: Repo {
                name: format!("repo-{i}"),
                path: i.to_string(),
                common_dir: i.to_string(),
                pinned: false,
                sync_disabled: false,
            },
            outcome,
            elapsed: None,
            message: String::new(),
        })
        .collect(),
    };
    batch.stop();
    assert_eq!(batch.completed(), 4);
    assert_eq!(batch.items[2].outcome, Outcome::Running);
    assert_eq!(batch.items[3].outcome, Outcome::Skipped);
    assert_eq!(batch.retry().len(), 1);
    assert_eq!(batch.retry()[0].path, "4");
}
