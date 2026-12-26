# Disland

Disland 是一个用 Rust 编写的 Windows 桌面灵动岛。它固定在屏幕顶部，显示本机 Codex 任务的标题、状态和计时。正常刷新不会展开窗口或抢走焦点。

![收起时，一条未读和两条进行中任务](./docs/design/island-concepts/codex/client/compact.png)

![展开的任务速览](./docs/design/island-concepts/codex/client/overview.png)

以上是 Windows 客户端在隔离测试目录中的运行截图，使用模拟标题。也可查看[更多任务](./docs/design/island-concepts/codex/client/more.png)、[完成详情](./docs/design/island-concepts/codex/client/completed.png)和[进行中详情](./docs/design/island-concepts/codex/client/running.png)。

## 快速开始

已有 Windows x64 版可直接运行 `disland.exe`。使用普通用户权限，电脑需有 Microsoft Edge WebView2 运行时和 Microsoft Visual C++ x64 运行库。用同一个 Windows 用户打开 Codex，客户端会读取本地会话。无需输入 API 密钥，无需安装 Node.js。

| 位置 | 用法 |
| --- | --- |
| 收起胶囊 | 蓝色缺口环表示进行中，绿色实点表示未读。点击 Codex 展开速览，点标题看详情 |
| 任务速览 | 最多三列。最新未读优先，接下来是进行中任务，有空位再补其余未读。同一会话最多占一列 |
| 更多 | 查看全部、未读或进行中，已读结果留在全部。返回时保留筛选和滚动位置 |
| 任务详情 | 显示完整标题、状态和计时。打开已结束的任务会标为已读，也可以改回未读。正在查看的任务刚完成时保留未读 |
| 收起 | 右上角箭头或切换到其他窗口直接收起，Esc 逐级返回 |
| 系统托盘 | 单击图标切换展开状态，右键图标或岛内空白处可切换曜石、云白、极光、暮霞，选择显示器、刷新或退出。F5 也可刷新 |

启动时默认收起，位于主屏工作区上方。全屏应用覆盖当前显示器时自动避让。再次启动同一数据目录下的客户端会展开已有窗口。显示器选择在本次运行期间有效，主题和阅读状态会保存。没有设置开机启动、全局快捷键或系统服务。

## 任务从哪里来

- 默认每 2 秒检查一次 `%USERPROFILE%\.codex`。设置 `CODEX_HOME` 可指定其他绝对路径，指向包含 `sessions` 的目录。只读 `session_index.jsonl` 和 `sessions` 下的 `rollout-*.jsonl`。不读凭据，不回写 Codex，不启动额外的 Codex 服务。
- 名称取自会话索引，缺失时显示「未命名任务」。正在执行时显示最近的事件类型，结束后显示结果状态和日志提供的用时。界面不显示指令、模型回复或工具输出。标题会显示在桌面上，分享屏幕时可从托盘退出。
- 首次连接时，每个会话仅保留最近一轮已有任务，已结束的结果默认为已读。之后的结果按轮次单独计数。只有明确的完成、失败或中断事件才结束计时。如果 Codex 异常退出且没有写入终态，可能继续显示进行中，直到该会话出现新一轮执行。
- 列表只覆盖本地可见的普通会话，排除归档和已识别的子代理。未读仅属于 Disland，与 Codex 内的阅读状态独立。日志格式可能随 Codex 版本变化。Wi-Fi 和音乐仍在[多场景概念稿](./docs/design/island-concepts/README.md)中。
- 默认把主题、首次连接时间和阅读标记保存在 `%LOCALAPPDATA%\Disland\state.json`，同级 `WebView2` 用作界面运行时目录。可以用 `DISLAND_DATA_DIR` 指定独立的可写绝对路径。请将它与 Codex 目录分开。

**读取问题**　如果出现「状态暂不可用」或「部分任务读取失败」，可打开速览查看上次同步时间。确认 Codex 已写入本地会话，检查运行用户、目录和文件权限，点击「重试」。数据恢复后自动更新。若提示「本地状态未保存」，检查数据目录权限和剩余空间。配置损坏时原文件会保留，退出后先备份再处理。

## 从源码构建

在 Windows x64 上准备 Rust 1.92 或更高版本的 MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。运行时依赖见上文。在仓库根目录用 PowerShell 运行以下命令。

```powershell
cargo build --release --locked
.\target\release\disland.exe
```

界面随程序编译。可以把 `target\release\disland.exe` 复制到其他目录独立运行。只检查数据源时运行下面的命令，输出仅含连接状态和计数等诊断信息，不展示标题、路径或会话标识。

```powershell
.\target\release\disland.exe --check | Out-String
$LASTEXITCODE
```

退出码 `0` 表示扫描和配置读取正常。`1` 表示目录不可读、扫描不完整或本地配置有误。只读检查不会创建阅读基线。初次使用、无未读且没有进行中的任务时，胶囊只显示空状态，历史可从「更多」查看。

## 验证

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
pwsh -NoProfile -File .\scripts\test-windows.ps1 -Capture
```

最后一条命令需要 PowerShell 7.4+ 和有交互桌面的 Windows，主屏可用区域至少 800 × 540 逻辑像素。脚本在 `target` 下创建隔离的模拟会话，通过 Windows UI 自动化操作发布版，覆盖显示、单实例、筛选、完成事件、阅读状态持久化和退出。运行时请勿切换前台窗口或操作测试岛。可去掉 `-Capture` 跳过截图，截图默认写入 `target\windows-smoke`。

手动复核时，在其他程序中持续打字并等待任务完成，确认焦点保持。展开后切到其他窗口，再进入和退出全屏。双屏环境通过右键菜单切换到不同缩放的显示器，确认顶部居中、圆角外可点击。休眠后恢复，确认任务刷新，托盘退出后原位置可正常点击。

## 参与开发

先读 [协作规范](./AGENTS.md)，确认任务范围和负责文件。**所有改动统一记录在 [CHANGELOG.md](./CHANGELOG.md)**，包括文档、测试和配置。无需新建记录文件。

下面用 PowerShell 演示如何从新克隆的仓库开始一项文档任务。已有本地仓库时，先检查当前分支和未提交的改动。

```powershell
git clone https://github.com/huaxiaojilzg/Disland.git
Set-Location -LiteralPath .\Disland
git status --short --branch
git switch -c docs/prototype-scope
```

修改文档后，在 `CHANGELOG.md` 的「未发布」下找到当天日期，追加提交标题、改动说明和验证结果，与文档一起提交。示例提交信息为 `docs(readme): 补充原型验收场景`。提交 Pull Request（PR）时，目标分支选 `main`。

## 仓库导航

| 入口 | 用途 |
| --- | --- |
| [客户端架构](./docs/architecture.md) | 采集、任务状态、Win32 外壳和界面之间的分工及验收步骤 |
| [Codex 任务原型](./docs/design/island-concepts/codex/README.md) | 原型图、离线交互预览和展示规则 |
| [AGENTS.md](./AGENTS.md) | 分工、Git 提交、验证和合并规范 |
| [CHANGELOG.md](./CHANGELOG.md) | 追加提交记录，查阅历史改动和发布版本 |
| [PR 模板](./.github/pull_request_template.md) | 提交评审前逐项检查 |

## 许可证

本项目采用 [MIT 许可证](./LICENSE)。
