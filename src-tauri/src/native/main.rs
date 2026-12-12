#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dialogs;
mod diff;
mod history;
mod jobs;
#[cfg(any(target_os = "macos", test))]
mod menu;
mod operations;
mod preview;
mod repos;
mod style;
#[cfg(test)]
mod tests;
mod views;

use cpui::{
    App, Appearance, Bitmap, Color, FileDialog, Font, IconName, Key, Options, Painter, Rect,
    Shortcut, Sizing, Theme, Ui, Waker, Window,
};
use dialogs::{Dialog, Modal};
use history::Feed;
use jobs::Jobs;
use operations::Batch;
use preview::{Source, Viewer};
use serde::{Deserialize, Serialize};
use sourceneo_lib::{model::*, service::Service};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use style::*;

const ID: &str = "dev.sourceneo.desktop";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default)]
enum Scheme {
    #[default]
    System,
    Light,
    Dark,
}
impl Scheme {
    fn appearance(self) -> Appearance {
        match self {
            Self::System => Appearance::System,
            Self::Light => Appearance::Light,
            Self::Dark => Appearance::Dark,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Preferences {
    scheme: Scheme,
    stacked: bool,
    sidebar: f32,
    stack_height: f32,
    diff_height: f32,
    files_width: f32,
    split: bool,
    size: (f32, f32),
    position: Option<(f32, f32)>,
    maximized: bool,
    last_repo: String,
    all_branches: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            scheme: Scheme::System,
            stacked: false,
            sidebar: 322.0,
            stack_height: 218.0,
            diff_height: 352.0,
            files_width: 198.0,
            split: true,
            size: (1280.0, 824.0),
            position: None,
            maximized: false,
            last_repo: String::new(),
            all_branches: false,
        }
    }
}

fn save<T: Serialize>(path: &Path, data: &T) -> std::io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    file.write_all(&serde_json::to_vec_pretty(data)?)?;
    file.persist(path)?;
    Ok(())
}

#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Hash)]
enum Tab {
    #[default]
    History,
    Changes,
    Compare,
    Worktrees,
    Stash,
    Logs,
}

#[derive(Default)]
struct Lists {
    worktrees: Vec<Worktree>,
    stashes: Vec<StashEntry>,
    comparison: Option<Comparison>,
    logs: Vec<LogEntry>,
    log_search: String,
    all_logs: bool,
    log_filter: u8,
    loading: bool,
    error: Option<String>,
}

struct Desktop {
    service: Arc<Service>,
    jobs: Jobs,
    prefs: Preferences,
    first_frame: bool,
    #[cfg(all(target_os = "macos", not(test)))]
    menu: Option<muda::Menu>,
    logo: Bitmap,
    repos: Vec<Repo>,
    groups: Vec<RepoGroup>,
    selected: String,
    checked: HashSet<String>,
    anchor: Option<(repos::Group, String)>,
    shift_on_press: bool,
    collapsed: HashSet<repos::Group>,
    filter: repos::Filter,
    search: String,
    statuses: HashMap<String, RepoStatus>,
    failures: HashMap<String, String>,
    schedule: HashMap<String, (Instant, u32)>,
    refreshing: HashSet<String>,
    status_queue: VecDeque<String>,
    next_refresh: Instant,
    busy: HashSet<String>,
    batch: Option<Batch>,
    tab: Tab,
    tab_counts: Option<(usize, usize)>,
    counts_request: Arc<()>,
    lists: Lists,
    tab_id: u64,
    feed: Feed,
    feeds: VecDeque<(String, Feed)>,
    viewer: Option<Viewer>,
    modal: Modal,
    notice: Option<(String, bool)>,
    clipboard: Option<String>,
    serial: u64,
    writing: usize,
}

impl Desktop {
    fn load(dir: &Path) -> Result<Self> {
        let service = Arc::new(Service::new(dir.join("repositories.json"))?);
        let settings = fs::read(dir.join("desktop.json")).and_then(|bytes| {
            serde_json::from_slice::<Preferences>(&bytes).map_err(std::io::Error::from)
        });
        match settings {
            Ok(prefs) => Ok(Self::new(service, prefs)),
            Err(e) => {
                let mut app = Self::new(service, Preferences::default());
                if e.kind() != std::io::ErrorKind::NotFound {
                    app.error(format!("无法读取窗口设置，已使用默认布局。{e}"));
                }
                Ok(app)
            }
        }
    }

    fn new(service: Arc<Service>, prefs: Preferences) -> Self {
        let repos = service.list();
        let selected = repos
            .iter()
            .find(|r| r.path == prefs.last_repo)
            .or_else(|| repos.first())
            .map(|r| r.path.clone())
            .unwrap_or_default();
        Self {
            jobs: Jobs::new(service.clone()),
            groups: service.groups(),
            service,
            first_frame: true,
            prefs,
            repos,
            selected,
            #[cfg(all(target_os = "macos", not(test)))]
            menu: None,
            logo: Bitmap::from_png(include_bytes!("../../icons/128x128.png")).expect("应用图标"),
            checked: HashSet::new(),
            anchor: None,
            shift_on_press: false,
            collapsed: HashSet::new(),
            filter: repos::Filter::default(),
            search: String::new(),
            statuses: HashMap::new(),
            failures: HashMap::new(),
            schedule: HashMap::new(),
            refreshing: HashSet::new(),
            status_queue: VecDeque::new(),
            next_refresh: Instant::now(),
            busy: HashSet::new(),
            batch: None,
            tab: Tab::History,
            tab_counts: None,
            counts_request: Arc::default(),
            lists: Lists::default(),
            tab_id: 0,
            feed: Feed::default(),
            feeds: VecDeque::new(),
            viewer: None,
            modal: Modal::default(),
            notice: None,
            clipboard: None,
            serial: 0,
            writing: 0,
        }
    }

    fn serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), false));
    }

    fn error(&mut self, error: impl ToString) {
        self.notice = Some((error.to_string(), true));
    }

    fn selected_repo(&self) -> Option<&Repo> {
        self.repos.iter().find(|r| r.path == self.selected)
    }

    fn first_frame(&mut self, ui: &mut Ui<'_>) {
        self.first_frame = false;
        #[cfg(all(target_os = "macos", not(test)))]
        match menu::install() {
            Ok(menu) => self.menu = Some(menu),
            Err(e) => self.error(e),
        }
        if let Some((x, y)) = self.prefs.position {
            if ui.monitors().iter().any(|m| {
                let area = m.work_area;
                x + 100.0 < area.right() && x >= area.x && y >= area.y && y + 50.0 < area.bottom()
            }) {
                ui.set_window_position(x, y);
            }
        }
        if self.prefs.maximized {
            ui.set_window_maximized(true);
        }
        if !self.selected.is_empty() && !self.feed.loading {
            self.load_tab();
            self.load_tab_counts();
        }
    }

    fn redraw(&mut self, ui: &mut Ui<'_>) {
        self.jobs.waker = ui.waker();
        if self.first_frame {
            self.first_frame(ui);
        } else {
            self.prefs.maximized = ui.window_maximized();
            if !self.prefs.maximized {
                self.prefs.size = ui.window_size();
                self.prefs.position = ui.window_position();
            }
        }
        while let Ok(done) = self.jobs.inbox.try_recv() {
            done(self);
        }
        if let Some(text) = self.clipboard.take() {
            ui.copy_text(text);
            self.notice("已复制到剪贴板");
        }
        if let Some((text, error)) = self.notice.take() {
            if error {
                ui.toast(text).danger().duration(Duration::from_secs(8));
            } else {
                ui.toast(text).success();
            }
        }
        if Instant::now() >= self.next_refresh && (ui.window_focused() || self.schedule.is_empty())
        {
            self.refresh(false);
        }
        if ui.window_focused() && !self.repos.is_empty() {
            ui.request_repaint_after(self.next_refresh.saturating_duration_since(Instant::now()));
        }
        self.pump_status();
        self.pump_batch();
        self.shortcuts(ui);
        self.window(ui);
        self.modal_ui(ui);
    }

    fn shortcuts(&mut self, ui: &mut Ui<'_>) {
        if self.modal.open() {
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('o')) {
            self.open(Dialog::add());
        }
        if ui.shortcut_pressed(Shortcut::command('f')) && !self.selected.is_empty() {
            self.search_history();
        }
        if ui.shortcut_pressed(Shortcut::command('r')) || ui.take_key(Key::F5) {
            self.reload();
        }
        if ui.shortcut_pressed(Shortcut::command(',')) {
            self.settings();
        }
        if !ui.dropped_files().is_empty() {
            self.import(
                ui.dropped_files()
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            );
        }
    }
}

impl App for Desktop {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.redraw(ui);
    }

    fn update(&mut self, app: &mut cpui::AppControl<'_>) {
        if app.windows().is_empty() {
            app.quit();
        } else if app.reopened() {
            app.focus_window(Window::MAIN);
        }
    }

    fn close_requested(&mut self, _: Window) -> bool {
        if self.writing != 0 || !self.busy.is_empty() {
            self.error("仍有仓库操作正在进行，请等它结束后再退出。");
            self.jobs.waker.wake();
            return false;
        }
        self.prefs.last_repo.clone_from(&self.selected);
        if let Err(e) = save(&config_dir().join("desktop.json"), &self.prefs) {
            eprintln!("无法保存窗口设置：{e}");
        }
        true
    }
}

fn config_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("SOURCENEO_CONFIG_DIR") {
        return PathBuf::from(path);
    }
    dirs::config_dir().expect("无法定位用户配置目录").join(ID)
}

fn launch() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let dir = config_dir();
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .read(true)
        .open(dir.join("desktop.lock"))?;
    if let Err(err) = fs2::FileExt::try_lock_exclusive(&lock) {
        if err.raw_os_error() == fs2::lock_contended_error().raw_os_error() {
            #[cfg(windows)]
            restore_running_window();
            return Ok(());
        }
        return Err(err.into());
    }
    let app = Desktop::load(&dir)?;
    let options = Options::new("SourceNeo")
        .app_id(ID)
        .icon(app.logo.clone())
        .size(app.prefs.size.0, app.prefs.size.1)
        .min_size(760, 580)
        .centered()
        .integrated_title_bar(true)
        .appearance(app.prefs.scheme.appearance())
        .themes(theme(false), theme(true));
    cpui::run(options, app)?;
    Ok(())
}

#[cfg(windows)]
fn restore_running_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsIconic, SetForegroundWindow, ShowWindowAsync, SW_RESTORE,
    };
    // This path runs only after the instance lock has been taken. The title
    // is a static nul-terminated string, and Win32 owns the window handle.
    unsafe {
        let window = FindWindowW(std::ptr::null(), windows_sys::w!("SourceNeo"));
        if !window.is_null() {
            if IsIconic(window) != 0 {
                ShowWindowAsync(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
    }
}

fn main() {
    if let Err(error) = launch() {
        eprintln!("SourceNeo 启动失败：{error}");
        struct Failure(String);
        impl App for Failure {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.column().fill().p(20).gap(16).children(|ui| {
                    ui.heading("SourceNeo 启动失败");
                    ui.scroll().fill().children(|ui| {
                        ui.text(&self.0).selectable();
                    });
                    if ui.button("关闭").clicked() {
                        ui.quit();
                    }
                });
            }
        }
        let _ = cpui::run(
            Options::new("SourceNeo").size(480, 230),
            Failure(error.to_string()),
        );
    }
}
