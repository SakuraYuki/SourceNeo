# 开发与验证

以下命令在仓库根目录执行。桌面应用由 Rust 构建，使用 [CPUI](https://github.com/DEEIX-AI/cpui) 绘制。沿用 `src-tauri` 目录名，方便原有构建脚本和归档流程继续工作。Tauri CLI 只负责把编译好的可执行文件封装成应用或安装程序。

## 本地运行

使用 Rust 1.90+ stable、Git 2.30+。在 macOS 13 及以上安装 Xcode Command Line Tools，Windows x64 使用 MSVC C++ Build Tools 和 Windows SDK。Git 需要在应用能找到的 PATH 中。从 Finder 启动时请注意，应用未必继承终端的 PATH。

```sh
cargo run --locked --manifest-path src-tauri/Cargo.toml
```

开发时建议隔离配置，避免读写日常使用的仓库列表。下面的脚本用本地 Git 创建独立的演示仓库和配置，输出 JSON。把其中的 `config` 绝对路径填入启动命令。

```sh
python3 scripts/create-fixtures.py
SOURCENEO_CONFIG_DIR="/path/from/output/config" cargo run --locked --manifest-path src-tauri/Cargo.toml
```

PowerShell 可以先设置 `$env:SOURCENEO_CONFIG_DIR`。调试版和发布版都接受这个环境变量。每个配置目录同时只允许运行一个原生实例。旧版使用另一套实例管理方式，两版共用配置时请先退出旧版。

## 测试

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features
```

常规测试包含原生窗口离屏交互和真实 Git 场景。最后一条只测 Git 服务。测试使用临时工作区、本地 bare remote 和回环地址，覆盖冲突、未提交文件、忽略文件保护、分叉整合、标签、锁、超时、工作树、Stash、代理和脱敏。

想检查中文排版、不同窗口大小、大文件滚动和首帧耗时，可以另跑下面两项离屏测试。界面截图写入 `artifacts/native/`，只使用演示数据。

```sh
cargo test --locked --release --manifest-path src-tauri/Cargo.toml --bin sourceneo -- --ignored --test-threads=1 --nocapture
```

以下命令只测 Git 服务。第一个参数是仓库数量（1–200），第二个是每个仓库的提交数（100–5,000）。测试会创建临时仓库，完成后自动清理。输出包括三轮批量状态刷新、累积查询和分页查询历史、首次打开提交以及切换文件的耗时。详见[测量条件与结果](validation.md)。

```sh
cargo run --locked --manifest-path src-tauri/Cargo.toml --no-default-features --example benchmark -- 20 1000
```

## 构建安装包

安装 Node.js 22.13+，用 npm 安装打包和格式检查工具。开发时 `npm run dev` 与 `npm run desktop` 都会直接打开原生窗口。

```sh
npm ci
npm run format:check
npm run check
npm test
npm run desktop:build -- --bundles app   # macOS
npm run desktop:build -- --bundles nsis  # Windows
```

打包脚本先执行锁定依赖的 Cargo release 构建，再用 CLI 的 `bundle --no-binary-patching` 封装产物。macOS 默认使用本地临时签名，最低系统版本为 13.0。Windows 打包时静态链接 MSVC 运行库，安装程序跳过 WebView2 安装。输出目录为 `src-tauri/target/release/bundle/`。

[默认构建工作流](../.github/workflows/build.yml) 在两套系统上检查、测试并生成附件。正式证书签名和公证由[独立工作流](release-signing.md)手动触发。两套工作流都不会自动发布 GitHub Release。

## 代码入口

- [主窗口](../src-tauri/src/native/main.rs) 管理单实例、窗口状态、主题和关闭时仍在运行的操作。[后台任务](../src-tauri/src/native/jobs.rs) 把 Git 调用移出绘制线程，快速换文件时跳过过期的读取请求。
- [仓库列表](../src-tauri/src/native/repos.rs) 和[批量操作](../src-tauri/src/native/operations.rs) 管理选择、分组、刷新和任务进度。各页签和弹窗分别在 [views.rs](../src-tauri/src/native/views.rs) 和 [dialogs.rs](../src-tauri/src/native/dialogs.rs)。
- [提交历史](../src-tauri/src/native/history.rs) 根据真实的父提交排布连线。[差异解析](../src-tauri/src/native/diff.rs) 为两种布局共用一份文本，[差异视图](../src-tauri/src/native/preview.rs) 只绘制可见行。
- [Git 服务](../src-tauri/src/service.rs) 协调共享 Git 目录的工作树、并发、同步和持久化。[Git 命令](../src-tauri/src/git.rs) 处理进程、输出上限、超时和错误。分页、扫描克隆、日志分别在 [history.rs](../src-tauri/src/history.rs)、[acquisition.rs](../src-tauri/src/acquisition.rs) 和 [journal.rs](../src-tauri/src/journal.rs)。
