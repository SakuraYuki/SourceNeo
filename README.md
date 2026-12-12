<p align="center">
  <img src="src-tauri/icons/128x128.png" width="88" alt="SourceNeo 图标">
</p>

# SourceNeo

SourceNeo 是一个中文的多仓库 Git 桌面客户端。在一个窗口里就能看出哪些项目有改动、需要拉取或遇到了冲突。点开提交即可逐文件对照代码，也可以只勾选需要的仓库，批量抓取或同步。

当前源码用 Rust 和 [CPUI](https://github.com/DEEIX-AI/cpui) 绘制界面，直接调用本机 Git。运行时无需浏览器、WebView2 或 Node.js。

![SourceNeo 原生桌面界面，使用演示仓库](docs/images/overview.png)

## 查看差异

并排视图左侧是修改前的代码，右侧是修改后的代码。两边各自排版，中间的色带连接对应位置。绿色表示新增，灰色表示删除，蓝色表示修改，颜色更深的部分标出改动的词。点击折叠行可以展开上下文，点击右侧色条可以跳到对应改动。也可以切到统一视图。

![原生并排差异视图，使用演示仓库](docs/images/diff.png)

并排视图的布局、滚动和配色参考了 [Winc v0.1.970](https://github.com/DEEIX-AI/Winc/tree/v0.1.970)，相关[署名](src-tauri/licenses/Winc-NOTICE.txt)和[许可](src-tauri/licenses/Winc-LICENSE.txt)随应用分发。

## 管理仓库

- 拖入本地目录、扫描父目录批量导入，或通过 HTTPS / SSH 克隆。支持分组、置顶、筛选和连续多选。
- 浏览提交图，按说明、作者、SHA 或路径搜索历史。查看工作区、暂存区、Stash 和上游分支的差异。
- 切换分支、查看工作树，在分支列表中确认并删除远端分支。抓取时会自动清理远端已删除分支的本机跟踪记录，保留本地分支和标签。
- 从仓库打开终端和编辑器。代码预览只读，提交和解决冲突留给外部工具。
- 刷新只检查本地状态。抓取和同步由你手动发起，可以先预览同步计划，也可以为指定仓库禁止同步。
- 批量操作最多同时处理三个仓库。停止排队会跳过尚未开始的任务，已经开始的 Git 操作会继续完成。失败项可单独重试。

![批量任务报告，使用演示数据](docs/images/batch-tasks.png)

同步遵循仓库的 Git 配置，遇到冲突、未提交改动或不明确的分支关系时会暂停。应用不会自动丢弃修改或强制推送。详见[同步规则与安全边界](docs/sync.md)。

## 运行与升级

从 v0.2.0 起，[GitHub Releases](https://github.com/SakuraYuki/SourceNeo/releases/latest) 提供原生版。支持 macOS 13+（Apple 芯片）和 Windows 10+（x64），需要可用的 Git 2.30+。

切换版本前请先退出旧版。原生版沿用已有的仓库列表、分组、置顶、同步限制、代理、外部工具和操作日志。第一次启动时跟随系统主题，窗口和面板布局会重新记忆。

从源码启动需要 Rust 1.90+ 及平台编译工具。进入仓库根目录后运行以下命令。

```sh
cargo run --locked --manifest-path src-tauri/Cargo.toml
```

## 文档

- [使用指南](docs/usage.md)
- [开发、测试和打包](docs/development.md)
- [签名构建](docs/release-signing.md)
- [本地测速和已验证的范围](docs/validation.md)
