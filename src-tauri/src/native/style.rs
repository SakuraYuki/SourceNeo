use super::*;
use chrono::{DateTime, Local};

pub fn theme(dark: bool) -> Theme {
    let base = if dark { Theme::dark() } else { Theme::light() };
    let c = |light, night| Color::hex(if dark { night } else { light });
    Theme {
        background: c(0xffffff, 0x1b1e26),
        surface: c(0xffffff, 0x242832),
        foreground: c(0x202b40, 0xe4e9f3),
        muted_foreground: c(0x616f85, 0xa2aec3),
        muted: c(0xf3f5f9, 0x222631),
        border: c(0xdfe4ed, 0x353b48),
        secondary: c(0xeceff5, 0x323846),
        success: c(0x16784f, 0x69cf9f),
        danger: c(0xbf3847, 0xff858b),
        warning: c(0x975b0b, 0xf2bc70),
        control_height: 24.,
        control_height_sm: 20.,
        font_size_sm: 11.,
        spacing: 4.,
        ..base
            .compact()
            .with_font_size(12)
            .with_radius(5)
            .with_accent(c(0x315ecc, 0x90afff))
    }
}

pub fn icon(ui: &mut Ui<'_>, name: IconName, title: &str) -> bool {
    ui.button(title)
        .icon(name)
        .ghost()
        .icon_only()
        .aria_label(title)
        .tooltip(title)
        .clicked()
}

pub fn section(ui: &mut Ui<'_>, title: &str) {
    ui.text(title).text_size(12).font_semibold().muted();
}

pub fn truncated(ui: &mut Ui<'_>, text: &str, font: Font, color: Color) -> cpui::Response {
    truncated_width(ui, text, font, color, Sizing::FILL)
}

pub fn truncated_width(
    ui: &mut Ui<'_>,
    text: &str,
    font: Font,
    color: Color,
    width: impl Into<Sizing>,
) -> cpui::Response {
    truncated_with_hint(ui, text, text, font, color, width)
}

fn truncated_with_hint(
    ui: &mut Ui<'_>,
    text: &str,
    hint: &str,
    font: Font,
    color: Color,
    width: impl Into<Sizing>,
) -> cpui::Response {
    // Plain CPUI labels have no hit box. The row tracks the label's exact
    // width and receives its clicks, which the enclosing row can forward.
    let (_, label) = ui.row().w(width).children_with_response(|ui| {
        ui.text(text)
            .font(font.kind)
            .font_weight(font.weight)
            .text_size(font.size)
            .text_color(color)
            .w_fill()
            .truncate();
    });
    // Match CPUI's rounding in text_node and wrap_texts.
    if label.hovered()
        && label.rect().w > 0.
        && ui.font_system().measure(font, text).ceil() > label.rect().w + 0.5
    {
        ui.tooltip(&label, hint);
    }
    label
}

// For equal directory names only, start at the first different directory.
// A batch and the sidebar can both refer to the same path.
pub fn repo_titles<'a>(repos: impl Iterator<Item = &'a Repo>) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let mut duplicates = HashMap::<_, Vec<_>>::new();
    for repo in repos {
        let path = repo.path.as_str();
        if let Some(previous) = names.insert(&repo.name, path) {
            if path != previous {
                duplicates
                    .entry(&repo.name)
                    .or_insert_with(|| vec![previous])
                    .push(path);
            }
        }
    }
    let mut titles = HashMap::new();
    for paths in duplicates.values() {
        let base = Path::new(paths[0]).ancestors().skip(1).find(|dir| {
            paths
                .iter()
                .all(|path| Path::new(path) != *dir && Path::new(path).starts_with(dir))
        });
        for &path in paths {
            let full = Path::new(path);
            let title = base
                .and_then(|dir| full.strip_prefix(dir).ok())
                .unwrap_or(full);
            titles.insert(path.to_owned(), title.to_string_lossy().into_owned());
        }
    }
    titles
}

pub fn repo_title(
    ui: &mut Ui<'_>,
    repo: &Repo,
    titles: &HashMap<String, String>,
    font: Font,
    color: Color,
) -> cpui::Response {
    match titles.get(&repo.path) {
        Some(title) => truncated_with_hint(ui, title, &repo.path, font, color, Sizing::FILL),
        None => truncated(ui, &repo.name, font, color),
    }
}

pub fn empty(ui: &mut Ui<'_>, name: IconName, message: &str) {
    let t = ui.theme();
    ui.column().fill().p(12).center().gap(9).children(|ui| {
        ui.icon(name).size(27).text_color(t.muted_foreground);
        ui.text(message).muted().line_clamp(4).selectable();
    });
}

pub fn waiting(ui: &mut Ui<'_>, message: &str) {
    ui.row().fill().center().gap(8).children(|ui| {
        ui.spinner().size(16);
        ui.text(message).muted();
    });
}

pub fn chip(ui: &mut Ui<'_>, text: impl std::fmt::Display, color: Color) {
    let bg = ui.theme().background.mix(color, 0.10);
    ui.row().rounded(4).px(5).py(1).bg(bg).children(|ui| {
        ui.text(text).text_size(11).font_medium().text_color(color);
    });
}

// Keep the desktop build usable with the project's Rust 1.90 toolchain.
pub fn prefix(text: &str, bytes: usize) -> &str {
    let mut end = bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub fn fit(p: &Painter<'_>, font: Font, text: &str, width: f32) -> String {
    fit_text(text, width, |s| p.measure(font, s))
}

pub fn fit_text(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> String {
    if text.len() < 1024 && measure(text) <= width {
        return text.to_owned();
    }
    let mut lo = 0;
    let mut hi = text.len().min(2048);
    let remaining = width - measure("…");
    if remaining < 0. {
        return String::new();
    }
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if measure(prefix(text, mid)) > remaining {
            hi = mid - 1;
        } else {
            lo = mid;
        }
    }
    format!("{}…", prefix(text, lo))
}

pub fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

pub fn time(date: &str) -> String {
    DateTime::parse_from_rfc3339(date)
        .map(|value| {
            value
                .with_timezone(&Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|_| date.to_owned())
}

pub fn clock(seconds: u64, full: bool) -> String {
    DateTime::from_timestamp(seconds as i64, 0)
        .map(|value| {
            value
                .with_timezone(&Local)
                .format(if full { "%Y-%m-%d %H:%M:%S" } else { "%H:%M" })
                .to_string()
        })
        .unwrap_or_default()
}

pub fn status_label(s: &RepoStatus) -> String {
    if !s.conflicts.is_empty() {
        return format!("{} 项冲突", s.conflicts.len());
    }
    if let Some(op) = &s.operation {
        return format!("{op} 未完成");
    }
    if s.kind == StatusKind::Error {
        return match s.error_kind.as_deref() {
            Some("tagConflict") => "标签冲突",
            Some("tagFetch") => "标签失败",
            Some("network") => "网络异常",
            Some("auth") => "认证失败",
            _ => "操作失败",
        }
        .into();
    }
    if s.head == "(initial)" {
        return "尚无提交".into();
    }
    if s.branch == "(detached)" {
        return "游离 HEAD".into();
    }
    if s.reason.as_deref() == Some("upstreamMissing") {
        return "上游失效".into();
    }
    if s.upstream.is_none() {
        return "未设上游".into();
    }
    match s.kind {
        StatusKind::Ahead => format!("待推送 ↑{}", s.ahead),
        StatusKind::Behind => format!("待拉取 ↓{}", s.behind),
        StatusKind::Diverged => format!("分叉 ↑{} ↓{}", s.ahead, s.behind),
        StatusKind::Synced => "已同步".into(),
        _ if s.changed > 0 => format!("{} 项改动", s.changed),
        _ => "需关注".into(),
    }
}

pub fn status_color(t: Theme, s: &RepoStatus) -> Color {
    match s.kind {
        StatusKind::Synced => t.success,
        StatusKind::Error | StatusKind::Conflict => t.danger,
        StatusKind::Ahead | StatusKind::Behind => t.accent,
        _ => t.warning,
    }
}

#[test]
fn duplicate_repositories_show_distinct_directories_and_ignore_repeated_paths() {
    let repos = ["/work/team-a/src/api", "/work/team-b/src/api", "/work/web"].map(|path| Repo {
        name: Path::new(path)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .into(),
        path: path.into(),
        common_dir: path.into(),
        pinned: false,
        sync_disabled: false,
    });
    let titles = repo_titles(repos.iter().chain(repos.iter()));
    assert_eq!(titles.len(), 2);
    assert_eq!(titles[&repos[0].path], "team-a/src/api");
    assert_eq!(titles[&repos[1].path], "team-b/src/api");
}

#[test]
fn tooltip_follows_the_width_of_the_rendered_label() {
    struct Label {
        width: f32,
        bounds: Rect,
    }
    impl App for Label {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let color = ui.theme().foreground;
            ui.row().w(self.width).children(|ui| {
                self.bounds = truncated(ui, "feature/切换分支", Font::mono(12.), color).rect();
            });
        }
    }

    let mut target = cpui::Offscreen::new(320., 100., 1.).unwrap();
    let mut ctx = cpui::Context::new(Theme {
        motion: 0.,
        ..theme(false)
    });
    let mut label = Label {
        width: 240.,
        bounds: Rect::default(),
    };
    let mut now = Instant::now();
    for (width, clipped) in [(240., false), (55., true), (240., false)] {
        label.width = width;
        for _ in 0..3 {
            ctx.input.pointer = Some((label.bounds.x + 5., label.bounds.y + 5.));
            ctx.input.time = Some(now);
            ctx.frame(&mut target, &mut label);
            now += Duration::from_millis(200);
        }
        assert_eq!(label.bounds.w, width);
        let tooltip = ctx
            .accessibility()
            .nodes
            .iter()
            .any(|(_, n)| n.role() == cpui::accesskit::Role::Tooltip);
        assert_eq!(tooltip, clipped);
    }
}
