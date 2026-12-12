#[derive(Clone, Copy, Debug, PartialEq)]
enum Language {
    Chinese,
    English,
}

fn language(preferences: impl IntoIterator<Item = impl AsRef<str>>) -> Language {
    for preference in preferences {
        let tag = preference.as_ref().split(['-', '_']).next().unwrap_or("");
        if tag.eq_ignore_ascii_case("zh") {
            return Language::Chinese;
        }
        if tag.eq_ignore_ascii_case("en") {
            return Language::English;
        }
    }
    Language::English
}

#[cfg(all(target_os = "macos", not(test)))]
pub fn install() -> muda::Result<muda::Menu> {
    use muda::{AboutMetadata, Menu, PredefinedMenuItem as Item, Submenu};
    use objc2_foundation::NSLocale;

    // Foundation respects the user's preferred languages, including app-specific overrides.
    let preferences: Vec<_> = NSLocale::preferredLanguages()
        .iter()
        .map(|item| item.to_string())
        .collect();
    let chinese = language(&preferences) == Language::Chinese;
    let text = |zh, en| if chinese { zh } else { en };
    let sep = Item::separator;
    let application = Submenu::with_items(
        "SourceNeo",
        true,
        &[
            &Item::about(
                Some(text("关于 SourceNeo", "About SourceNeo")),
                Some(AboutMetadata {
                    name: Some("SourceNeo".into()),
                    version: Some(env!("CARGO_PKG_VERSION").into()),
                    ..Default::default()
                }),
            ),
            &sep(),
            &Item::services(Some(text("服务", "Services"))),
            &sep(),
            &Item::hide(Some(text("隐藏 SourceNeo", "Hide SourceNeo"))),
            &Item::hide_others(Some(text("隐藏其他", "Hide Others"))),
            &Item::show_all(Some(text("全部显示", "Show All"))),
            &sep(),
            &Item::quit(Some(text("退出 SourceNeo", "Quit SourceNeo"))),
        ],
    )?;
    let file = Submenu::with_items(
        text("文件", "File"),
        true,
        &[&Item::close_window(Some(text("关闭窗口", "Close Window")))],
    )?;
    let edit = Submenu::new(text("编辑", "Edit"), true);
    for (id, zh, en) in [
        ("z", "撤销", "Undo"),
        ("Z", "重做", "Redo"),
        ("x", "剪切", "Cut"),
        ("c", "复制", "Copy"),
        ("v", "粘贴", "Paste"),
        ("a", "全选", "Select All"),
    ] {
        use muda::accelerator::{Key, KeyAccelerator, Modifiers};
        if id == "x" {
            edit.append(&sep())?;
        }
        let item = muda::MenuItem::with_id(id, text(zh, en), true, None);
        let mut mods = Modifiers::META;
        if id == "Z" {
            mods |= Modifiers::SHIFT;
        }
        item.set_key_accelerator(Some(KeyAccelerator::new(
            mods,
            Key::Character(id.to_ascii_lowercase()),
        )))?;
        edit.append(&item)?;
    }
    muda::MenuEvent::set_event_handler(Some(forward_edit));
    let view = Submenu::with_items(
        text("显示", "View"),
        true,
        &[&Item::fullscreen(Some(text(
            "切换全屏幕",
            "Toggle Full Screen",
        )))],
    )?;
    let window = Submenu::with_items(
        text("窗口", "Window"),
        true,
        &[
            &Item::minimize(Some(text("最小化", "Minimize"))),
            &Item::zoom(Some(text("缩放", "Zoom"))),
            &sep(),
            &Item::close_window(Some(text("关闭窗口", "Close Window"))),
        ],
    )?;
    let help = Submenu::with_items(text("帮助", "Help"), true, &[])?;
    let menu = Menu::with_items(&[&application, &file, &edit, &view, &window, &help])?;
    menu.init_for_nsapp();
    window.set_as_windows_menu_for_nsapp();
    help.set_as_help_menu_for_nsapp();
    Ok(menu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chooses_first_supported_preferred_language() {
        assert_eq!(language(["zh-Hans-CN", "en-US"]), Language::Chinese);
        assert_eq!(language(["en-US", "zh-Hans"]), Language::English);
        assert_eq!(language(["fr-FR", "ZH_TW"]), Language::Chinese);
        assert_eq!(language(["de-DE"]), Language::English);
        assert_eq!(language([] as [&str; 0]), Language::English);
    }
}

// CPUI edits its own text buffers. AppKit's standard copy:/paste: actions
// target NSTextView, so route edits to this window's responder as shortcuts.
// These events stay in-process and never go to the system event queue.
#[cfg(all(target_os = "macos", not(test)))]
fn forward_edit(event: muda::MenuEvent) {
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags as Flags, NSEventType};
    use objc2_foundation::{MainThreadMarker, NSPoint, NSString};

    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(main);
    let Some(window) = app.keyWindow() else {
        return;
    };
    let Some(view) = window.firstResponder() else {
        return;
    };
    let key = event.id.0.as_str();
    let code = match key {
        "a" => 0,
        "z" | "Z" => 6,
        "x" => 7,
        "c" => 8,
        "v" => 9,
        _ => return,
    };
    if let Some(pressed) = app
        .currentEvent()
        .filter(|e| e.r#type() == NSEventType::KeyDown)
    {
        view.keyDown(&pressed);
        return;
    }
    // Clicking a menu item has no key event. Translate that one command
    // and restore the physical modifiers immediately afterwards.
    let mut modifiers = Flags::Command;
    if key == "Z" {
        modifiers |= Flags::Shift;
    }
    let text = NSString::from_str(key);
    let make = |kind, flags| {
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind, NSPoint::ZERO, flags, 0., window.windowNumber(), None, &text, &text, false, code)
    };
    if let (Some(down), Some(up)) = (
        make(NSEventType::KeyDown, modifiers),
        make(NSEventType::KeyUp, NSEvent::modifierFlags_class()),
    ) {
        view.keyDown(&down);
        view.keyUp(&up);
    }
}
