use crate::model::*;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToolSettings {
    pub terminal: String,
    pub editor: String,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCandidate {
    pub name: String,
    pub path: String,
    pub installed: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSuggestions {
    pub terminals: Vec<ToolCandidate>,
    pub editors: Vec<ToolCandidate>,
}

#[derive(Debug)]
pub struct LaunchSpec {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub terminal: bool,
}

const EDITORS: [&str; 3] = ["VS Code", "Cursor", "Winc"];
const MAC_EDITOR_BUNDLES: [&[&str]; 3] = [
    &["Visual Studio Code.app"],
    &["Cursor.app"],
    &["winc.app", "Winc.app"],
];
const MAC_EDITOR_EXECUTABLES: [&[&str]; 3] = [
    &["Contents/MacOS/Electron", "Contents/Resources/app/bin/code"],
    &[
        "Contents/MacOS/Cursor",
        "Contents/MacOS/Electron",
        "Contents/Resources/app/bin/cursor",
    ],
    &["Contents/MacOS/winc"],
];

fn env_path(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

fn path_entries() -> Vec<PathBuf> {
    std::env::var_os("PATH").map_or_else(Vec::new, |path| {
        std::env::split_paths(&path)
            .filter(|p| p.is_absolute())
            .collect()
    })
}

fn powershell_path() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32/WindowsPowerShell/v1.0/powershell.exe")
}

fn app_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"))
        && path.is_dir()
        && path.join("Contents/Info.plist").is_file()
}

fn candidate(
    name: &str,
    suggested: PathBuf,
    paths: impl IntoIterator<Item = PathBuf>,
    exists: impl Fn(&Path) -> bool,
) -> ToolCandidate {
    let actual = paths.into_iter().find(|p| p.is_absolute() && exists(p));
    ToolCandidate {
        name: name.into(),
        installed: actual.is_some(),
        is_default: false,
        path: actual.unwrap_or(suggested).to_string_lossy().into_owned(),
    }
}

fn editor_suggestions(windows: bool) -> Vec<ToolCandidate> {
    let search = path_entries();
    let mut editors = Vec::new();
    if windows {
        let local = env_path("LOCALAPPDATA");
        let program_files = env_path("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into());
        let profile = env_path("USERPROFILE");
        for (name, (exe, folder)) in EDITORS.into_iter().zip([
            ("Code.exe", "Microsoft VS Code"),
            ("Cursor.exe", "cursor"),
            ("winc.exe", "Winc"),
        ]) {
            let per_user = local
                .as_ref()
                .map(|p| p.join("Programs").join(folder).join(exe));
            let system = program_files.join(folder).join(exe);
            let suggested = per_user.clone().unwrap_or_else(|| system.clone());
            let mut paths: Vec<_> = per_user.into_iter().chain([system]).collect();
            if name == "Winc" {
                paths.extend(profile.as_ref().map(|p| p.join("scoop/shims/winc.exe")));
            } else if name == "VS Code" {
                paths.extend(local.as_ref().map(|p| p.join(folder).join(exe)));
            }
            for directory in &search {
                paths.push(directory.join(exe));
                // The VS Code and Cursor installers put their command shims in bin/.
                if name != "Winc"
                    && directory
                        .file_name()
                        .is_some_and(|p| p.eq_ignore_ascii_case("bin"))
                {
                    paths.push(directory.join("..").join(exe));
                }
            }
            editors.push(candidate(name, suggested, paths, Path::is_file));
        }
    } else {
        let system = Path::new("/Applications");
        let home = env_path("HOME").map(|p| p.join("Applications"));
        for (index, (name, cli)) in EDITORS
            .into_iter()
            .zip(["code", "cursor", "winc"])
            .enumerate()
        {
            let bundles = MAC_EDITOR_BUNDLES[index];
            let executables = MAC_EDITOR_EXECUTABLES[index];
            let suggested = system.join(bundles[0]).join(executables[0]);
            let mut paths = Vec::new();
            for base in std::iter::once(system).chain(home.as_deref()) {
                for bundle in bundles {
                    paths.extend(executables.iter().map(|exe| base.join(bundle).join(exe)));
                }
            }
            for base in [Path::new("/opt/homebrew/bin"), Path::new("/usr/local/bin")]
                .into_iter()
                .chain(search.iter().map(PathBuf::as_path))
            {
                paths.push(base.join(cli));
            }
            editors.push(candidate(name, suggested, paths, Path::is_file));
        }
    }
    if let Some(first) = editors.iter_mut().find(|editor| editor.installed) {
        first.is_default = true;
    }
    editors
}

pub fn suggestions(windows: bool) -> ToolSuggestions {
    let mut terminals = if windows {
        let search = path_entries();
        let program_files = env_path("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into());
        let windows_apps = env_path("LOCALAPPDATA").map(|p| p.join("Microsoft/WindowsApps"));
        let system = env_path("SystemRoot")
            .unwrap_or_else(|| "C:\\Windows".into())
            .join("System32");
        [
            ("PowerShell", "powershell.exe", powershell_path()),
            (
                "PowerShell 7",
                "pwsh.exe",
                program_files.join("PowerShell/7/pwsh.exe"),
            ),
            (
                "Windows Terminal",
                "wt.exe",
                windows_apps.map_or_else(|| "wt.exe".into(), |p| p.join("wt.exe")),
            ),
            ("命令提示符", "cmd.exe", system.join("cmd.exe")),
        ]
        .into_iter()
        .map(|(name, exe, suggested)| {
            let paths =
                std::iter::once(suggested.clone()).chain(search.iter().map(|p| p.join(exe)));
            candidate(name, suggested.clone(), paths, Path::is_file)
        })
        .collect::<Vec<_>>()
    } else {
        let home = env_path("HOME").map(|p| p.join("Applications"));
        [
            ("Terminal", "/System/Applications/Utilities/Terminal.app"),
            ("iTerm2", "/Applications/iTerm.app"),
            ("Warp", "/Applications/Warp.app"),
            ("Ghostty", "/Applications/Ghostty.app"),
            ("WezTerm", "/Applications/WezTerm.app"),
        ]
        .into_iter()
        .map(|(name, location)| {
            let suggested = PathBuf::from(location);
            let alternate = if name == "Terminal" {
                Some(PathBuf::from("/Applications/Utilities/Terminal.app"))
            } else {
                home.as_ref()
                    .zip(suggested.file_name())
                    .map(|(p, app)| p.join(app))
            };
            let paths = std::iter::once(suggested.clone()).chain(alternate);
            candidate(name, suggested, paths, app_bundle)
        })
        .collect()
    };
    terminals[0].is_default = true;
    ToolSuggestions {
        terminals,
        editors: editor_suggestions(windows),
    }
}

fn editor_args(root: &str, editor: &str) -> Vec<String> {
    if matches!(editor, "VS Code" | "Cursor") {
        vec!["--new-window".into(), root.into()]
    } else {
        vec![root.into()]
    }
}

fn custom_editor(path: &Path) -> &str {
    let name = path.file_name().unwrap_or_default();
    if name.eq_ignore_ascii_case("code") || name.eq_ignore_ascii_case("code.exe") {
        "VS Code"
    } else if name.eq_ignore_ascii_case("cursor") || name.eq_ignore_ascii_case("cursor.exe") {
        "Cursor"
    } else if name.eq_ignore_ascii_case("electron") {
        if path.ancestors().any(|p| {
            p.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("Visual Studio Code.app"))
        }) {
            "VS Code"
        } else if path.ancestors().any(|p| {
            p.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("Cursor.app"))
        }) {
            "Cursor"
        } else {
            ""
        }
    } else {
        ""
    }
}

pub fn plan(root: &str, kind: &str, settings: &ToolSettings, windows: bool) -> Result<LaunchSpec> {
    let custom = match kind {
        "terminal" => &settings.terminal,
        "editor" => &settings.editor,
        _ => return Err(GitError::new("tool", "未知工具类型")),
    };
    let mut spec = LaunchSpec {
        executable: PathBuf::new(),
        args: vec![],
        cwd: PathBuf::from(root),
        terminal: kind == "terminal",
    };
    if !custom.is_empty() {
        let path = Path::new(custom);
        if path.is_absolute() && !windows && app_bundle(path) {
            if kind == "editor" {
                let bundle = path.file_name().unwrap_or_default();
                for (index, names) in MAC_EDITOR_BUNDLES.iter().enumerate() {
                    if bundle.eq_ignore_ascii_case(names[0]) {
                        if let Some(executable) = MAC_EDITOR_EXECUTABLES[index]
                            .iter()
                            .map(|p| path.join(p))
                            .find(|p| p.is_file())
                        {
                            spec.executable = executable;
                            spec.args = editor_args(root, EDITORS[index]);
                            return Ok(spec);
                        }
                    }
                }
            }
            spec.executable = "/usr/bin/open".into();
            spec.args = vec!["-a".into(), custom.clone(), root.into()];
            return Ok(spec);
        }
        if !path.is_absolute()
            || !path.is_file()
            || (windows
                && path
                    .extension()
                    .is_none_or(|e| !e.eq_ignore_ascii_case("exe")))
        {
            return Err(GitError::new(
                "tool",
                "请在“外部工具设置”填写存在的工具完整路径（Windows 为 .exe，macOS 可选择 .app），不支持命令模板",
            ));
        }
        spec.executable = path.into();
        if kind == "editor" {
            spec.args = editor_args(root, custom_editor(path));
        }
    } else if kind == "terminal" {
        if windows {
            spec.executable = powershell_path();
        } else {
            spec.executable = "/usr/bin/open".into();
            spec.args = vec!["-a".into(), "Terminal".into(), root.into()];
        }
    } else {
        let editor = editor_suggestions(windows)
            .into_iter()
            .find(|editor| editor.is_default)
            .ok_or_else(|| {
                GitError::new(
                    "tool",
                    "未检测到 VS Code / Cursor / Winc，请在“外部工具设置”中选择或填写编辑器路径",
                )
            })?;
        spec.executable = editor.path.into();
        spec.args = editor_args(root, &editor.name);
    }
    if windows
        && spec.terminal
        && spec.executable.file_name().is_some_and(|name| {
            name.eq_ignore_ascii_case("powershell.exe") || name.eq_ignore_ascii_case("pwsh.exe")
        })
    {
        spec.args = [
            "-NoLogo",
            "-NoProfile",
            "-NoExit",
            "-Command",
            "Set-Location -LiteralPath $env:SOURCENEO_REPO_ROOT",
        ]
        .into_iter()
        .map(String::from)
        .collect();
    } else if windows
        && spec.terminal
        && spec
            .executable
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("wt.exe"))
    {
        spec.args = vec!["-d".into(), root.into()];
    }
    Ok(spec)
}

pub fn launch_with<T>(
    spec: &LaunchSpec,
    spawn: impl FnOnce(&mut Command) -> std::io::Result<T>,
) -> Result<T> {
    let mut command = Command::new(&spec.executable);
    command
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .env("SOURCENEO_REPO_ROOT", &spec.cwd);
    // An interactive terminal must not inherit NUL streams. In a GUI process,
    // unspecified streams let CREATE_NEW_CONSOLE initialize the console handles.
    if !spec.terminal {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A user-requested interactive terminal needs its own visible console.
        if spec.terminal {
            command.creation_flags(0x00000010);
        } else {
            command.creation_flags(0x08000000);
        }
    }
    spawn(&mut command)
        .map_err(|e| GitError::new("tool", format!("启动失败：{e}。请检查外部工具设置后重试")))
}

pub fn launch(spec: &LaunchSpec) -> Result<()> {
    let mut child = launch_with(spec, |command| command.spawn())?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
    while std::time::Instant::now() < deadline {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| GitError::new("tool", e.to_string()))?
        {
            return if status.success() {
                Ok(())
            } else {
                Err(GitError::new(
                    "tool",
                    format!("工具启动后立即退出（{status}），请检查外部工具设置后重试"),
                ))
            };
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_report_candidate_order_paths_and_defaults() {
        let suggestions = suggestions(cfg!(windows));
        assert_eq!(
            suggestions
                .editors
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            EDITORS,
        );
        let first = suggestions.editors.iter().position(|e| e.installed);
        for (index, editor) in suggestions.editors.iter().enumerate() {
            assert_eq!(editor.is_default, first == Some(index));
            assert_eq!(editor.installed, Path::new(&editor.path).is_file());
            assert!(Path::new(&editor.path).is_absolute());
        }
        assert_eq!(
            suggestions.terminals[0].name,
            if cfg!(windows) {
                "PowerShell"
            } else {
                "Terminal"
            }
        );
        assert!(suggestions.terminals[0].is_default);
        assert!(suggestions.terminals[1..].iter().all(|t| !t.is_default));
        let json = serde_json::to_value(&suggestions).unwrap();
        assert_eq!(json["terminals"][0]["isDefault"], true);
    }

    #[test]
    fn known_executables_use_tool_specific_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("中文 repo");
        let root = root.to_str().unwrap();
        for (name, kind, args) in [
            ("winc.exe", "editor", vec![root]),
            ("Code.exe", "editor", vec!["--new-window", root]),
            ("Cursor.exe", "editor", vec!["--new-window", root]),
            ("wt.exe", "terminal", vec!["-d", root]),
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, "").unwrap();
            let mut settings = ToolSettings::default();
            if kind == "terminal" {
                settings.terminal = path.to_string_lossy().into_owned();
            } else {
                settings.editor = path.to_string_lossy().into_owned();
            }
            let spec = plan(root, kind, &settings, true).unwrap();
            assert_eq!(spec.executable, path);
            assert_eq!(spec.args, args);
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn mac_app_bundles_launch_from_paths_containing_spaces() {
        let dir = tempfile::tempdir().unwrap();
        let root = "/tmp/中文 repo";
        for (bundle, kind, internal, args) in [
            ("Winc.app", "editor", Some("winc"), vec![root]),
            (
                "Visual Studio Code.app",
                "editor",
                Some("Electron"),
                vec!["--new-window", root],
            ),
            (
                "Cursor.app",
                "editor",
                Some("Cursor"),
                vec!["--new-window", root],
            ),
            ("iTerm.app", "terminal", None, vec![]),
            ("Other Editor.app", "editor", None, vec![]),
        ] {
            let path = dir.path().join(bundle);
            let contents = path.join("Contents");
            std::fs::create_dir_all(contents.join("MacOS")).unwrap();
            std::fs::write(contents.join("Info.plist"), "").unwrap();
            let mut settings = ToolSettings::default();
            if kind == "terminal" {
                settings.terminal = path.to_string_lossy().into_owned();
            } else {
                settings.editor = path.to_string_lossy().into_owned();
            }
            if let Some(exe) = internal {
                let exe = contents.join("MacOS").join(exe);
                std::fs::write(&exe, "").unwrap();
                let spec = plan(root, kind, &settings, false).unwrap();
                assert_eq!(spec.executable, exe);
                assert_eq!(spec.args, args);
            } else {
                let spec = plan(root, kind, &settings, false).unwrap();
                assert_eq!(spec.executable, Path::new("/usr/bin/open"));
                assert_eq!(spec.args, ["-a", path.to_str().unwrap(), root]);
            }
        }
        let invalid = dir.path().join("Incomplete.app");
        std::fs::create_dir(&invalid).unwrap();
        assert!(plan(
            root,
            "editor",
            &ToolSettings {
                editor: invalid.to_string_lossy().into_owned(),
                ..ToolSettings::default()
            },
            false
        )
        .is_err());
    }
    #[test]
    fn plans_pass_paths_as_arguments_and_cwd_without_shell_templates() {
        let root = "C:\\中文 space & '$; [x]";
        let spec = plan(root, "terminal", &ToolSettings::default(), true).unwrap();
        launch_with(&spec, |command| {
            assert_eq!(command.get_current_dir(), Some(Path::new(root)));
            assert_eq!(
                command.get_args().last().unwrap(),
                "Set-Location -LiteralPath $env:SOURCENEO_REPO_ROOT"
            );
            Ok(())
        })
        .unwrap();
        let mac = plan(
            "/tmp/中文 ; '$ space",
            "terminal",
            &ToolSettings::default(),
            false,
        )
        .unwrap();
        assert_eq!(mac.executable, Path::new("/usr/bin/open"));
        assert_eq!(mac.args, ["-a", "Terminal", "/tmp/中文 ; '$ space"]);
        let failure = launch_with(&spec, |_| {
            Err::<(), _>(std::io::Error::from(std::io::ErrorKind::NotFound))
        })
        .unwrap_err();
        assert!(failure.message.contains("外部工具设置"));
        let settings = ToolSettings {
            terminal: "powershell.exe -Command evil".into(),
            editor: String::new(),
        };
        assert!(plan(root, "terminal", &settings, true).is_err());
        let editor = ToolSettings {
            terminal: String::new(),
            editor: std::env::current_exe().unwrap().to_str().unwrap().into(),
        };
        let spec = plan(root, "editor", &editor, cfg!(windows)).unwrap();
        launch_with(&spec, |command| {
            assert_eq!(command.get_args().collect::<Vec<_>>(), [root]);
            assert_eq!(command.get_current_dir(), Some(Path::new(root)));
            Ok(())
        })
        .unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_real_process_preserves_unicode_shell_characters_and_cwd() {
        use std::os::windows::process::CommandExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("中文 space & '$; [x]");
        std::fs::create_dir(&root).unwrap();
        let mut spec = plan(
            root.to_str().unwrap(),
            "terminal",
            &ToolSettings::default(),
            true,
        )
        .unwrap();
        spec.args.retain(|arg| arg != "-NoExit");
        spec.args.last_mut().unwrap().push_str("; [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; [Console]::Write((Get-Location).ProviderPath)");
        let output = launch_with(&spec, |command| {
            // Test helper stays hidden; production uses a visible console.
            command
                .creation_flags(0x08000000)
                .stdout(Stdio::piped())
                .output()
        })
        .unwrap();
        assert!(output.status.success());
        let actual = String::from_utf8_lossy(&output.stdout);
        let expected = std::fs::canonicalize(&root).unwrap();
        assert_eq!(
            std::fs::canonicalize(actual.trim_start_matches('\u{feff}')).unwrap(),
            expected
        );
        let settings = ToolSettings {
            terminal: spec.executable.to_str().unwrap().into(),
            editor: String::new(),
        };
        let mut custom = plan(root.to_str().unwrap(), "terminal", &settings, true).unwrap();
        assert!(custom
            .args
            .iter()
            .any(|arg| arg == "Set-Location -LiteralPath $env:SOURCENEO_REPO_ROOT"));
        custom.args.retain(|arg| arg != "-NoExit");
        custom.args.last_mut().unwrap().push_str("; [Console]::OutputEncoding = [System.Text.Encoding]::UTF8; [Console]::Write((Get-Location).ProviderPath)");
        let custom_output = launch_with(&custom, |command| {
            command
                .creation_flags(0x08000000)
                .stdout(Stdio::piped())
                .output()
        })
        .unwrap();
        assert!(custom_output.status.success());
        assert_eq!(
            std::fs::canonicalize(
                String::from_utf8_lossy(&custom_output.stdout).trim_start_matches('\u{feff}')
            )
            .unwrap(),
            expected
        );
    }

    #[cfg(windows)]
    #[test]
    fn immediately_failed_tool_is_reported_instead_of_success() {
        let root = tempfile::tempdir().unwrap();
        let spec = LaunchSpec {
            executable: PathBuf::from(std::env::var_os("SystemRoot").unwrap())
                .join("System32/cmd.exe"),
            args: vec!["/d".into(), "/c".into(), "exit 7".into()],
            cwd: root.path().into(),
            terminal: false,
        };
        assert!(launch(&spec).unwrap_err().message.contains("立即退出"));
    }
}
