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
        ..base
            .compact()
            .with_font_size(13)
            .with_radius(6)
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
    ui.row().rounded(5).px(6).py(2).bg(bg).children(|ui| {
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
    if width < 10.0 {
        return String::new();
    }
    if text.len() < 1024 && p.measure(font, text) <= width {
        return text.to_owned();
    }
    let mut lo = 0;
    let mut hi = text.len().min(2048);
    let remaining = width - p.measure(font, "…");
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if p.measure(font, prefix(text, mid)) > remaining {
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
