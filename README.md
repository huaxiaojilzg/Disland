# Disland

**简体中文** · [English](./README.en.md)　｜　[下载 Windows x64 版](https://github.com/huaxiaojilzg/Disland/releases/latest) · [更新记录](./CHANGELOG.md)

Disland 把本机 Codex 任务放在 Windows 屏幕顶边。蓝点表示正在运行，绿点表示有未读结果。点一下常驻条展开速览，点任务标题回到会话，点状态查看本轮用时。后台刷新和完成问候都不会抢走输入焦点。

![任务速览中，一项任务已完成，另两项正在更新文件和执行命令](./docs/design/cat-island/overview.png)

[收起的常驻条](./docs/design/cat-island/compact.png) · [全部任务](./docs/design/cat-island/more.png) · [任务详情](./docs/design/cat-island/detail.png) · [完成问候](./docs/design/cat-island/greeting.png) · [蓝点动效](./docs/design/cat-island/status-breathing.gif)

上图和各视图截图使用[离线演示](./docs/design/cat-island/index.html)中的模拟任务。下载源码后用浏览器打开该页面，即可试用拉绳、同一会话再次运行、阅读标记和语言切换。

> **版本提示**　本文介绍当前源码。v0.2.7 的客户端还没有语言选项。要在双语版本发布前试用，请按下方[源码构建](#从源码构建)步骤运行。

## 安装与启动

1. 在 [GitHub Releases](https://github.com/huaxiaojilzg/Disland/releases/latest) 的 **Assets** 下载以 `-windows-x64-setup.exe` 结尾的安装程序和同版 `SHA256SUMS.txt`。v0.2.7 未做代码签名，Windows 可能提示发布者未知。可在下载目录用 PowerShell 计算 SHA-256，与校验文件中的值比对。
2. 如果已有 Disland 在运行，先从托盘退出。双击安装程序，按向导完成安装。默认安装到 `%LOCALAPPDATA%\Programs\Disland`，创建开始菜单入口，桌面快捷方式可选。无需管理员权限。若缺少 [Microsoft Edge WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/#download)，请先安装常青版运行时再重试。
3. 从开始菜单启动 Disland，用同一 Windows 账户打开 Codex。无需 API 密钥或 Node.js。首次连接前已结束的任务默认已读，在「更多 → 全部」中可以查看。

以 v0.2.7 安装包为例，其他版本请替换文件名中的版本号。

```powershell
Get-FileHash -Algorithm SHA256 .\Disland-0.2.7-windows-x64-setup.exe
```

**升级与卸载**　退出后运行新安装包即可升级。要卸载，请打开 Windows「设置 → 应用」，找到 Disland 并选择「卸载」。升级和卸载均保留本地偏好、阅读记录和 WebView2 数据。回退时先卸载新版，再安装旧版。使用免安装版时也请先退出旧进程。

## 语言和小猫设置

展开常驻条，点右上角齿轮进入 **灵动岛设置**。也可以右键托盘图标或岛内空白处，直接选择 **语言 → 简体中文 / English**。如果当前是英文界面，入口为 **Island settings → Language**。

![灵动岛设置中可以选择跟随系统、简体中文或 English，并独立开关拉绳和完成问候](./docs/design/cat-island/settings.png)

| 设置 | 默认值 | 使用方式 |
| --- | --- | --- |
| 界面语言 | 跟随系统 | Windows 显示语言为中文时使用简体中文，其余使用英文。可随时改为固定语言。界面、时间、提示和托盘菜单立即更新，保留原始会话标题、筛选和阅读标记 |
| 显示拉绳小猫 | 开启 | 点按小猫切换收展。下拉至少 32 个逻辑像素展开，上推同样距离收起。短拉后松手回弹，Esc 取消。关闭后仍可点常驻条 |
| 完成时小猫问候 | 开启 | 收起时观察到任务成功完成，小猫会静音挥爪约两秒。连续完成合并提示。全屏、启动回放、断线恢复、失败和中断时跳过 |
| 显示器 | 主屏 | 多屏时从右键菜单选择，限本次运行。窗口贴合工作区顶边，避开顶部任务栏及当前屏幕的全屏应用 |

语言和两个小猫开关自动保存，重启继续生效。安装向导中的语言只用于安装过程。界面使用「黑猫值班」主题，收起时为纯黑，展开时为石墨灰。Windows 开启减少动态效果后，蓝点和问候会静态显示。

## 日常操作

| 操作 | 结果 |
| --- | --- |
| 点常驻条任意位置，或选中后按 Enter、空格 | 展开速览，保留未读。最多三列，依次展示最新未读、进行中和其余未读，同一会话只占一列 |
| 点任务标题或「在 Codex 打开」 | 请求打开对应会话。已结束的结果会标为已读，即使跳转失败也一样。手动保留的未读例外 |
| 点状态、计时或摘要 | 打开详情。查看已结束的结果会自动标为已读。在详情停留时任务刚好完成，可点「已完成」确认查看 |
| 在详情点「标为未读」 | 提醒会一直保留，直到手动标为已读。原会话开始新一轮后，旧提醒显示在「更多」里，带「历史」前缀 |
| 选择「更多」 | 按全部、未读或进行中筛选。已读结果留在全部。从详情或设置返回时保留筛选和滚动位置 |
| 按 Esc、点向上箭头或切换窗口 | Esc 逐级返回，箭头和切换窗口直接收起。按 F5 可立即刷新 |
| 使用系统托盘 | 单击图标切换收展，右键打开菜单或退出。再次启动同一数据目录下的程序会展开现有窗口 |

**会话跳转**　Disland 根据本地任务生成[会话链接](https://learn.chatgpt.com/docs/app/commands)，通过 Windows 打开 Codex。如果未确认跳转，会核对官方客户端和前台窗口，再尝试通过 UI 自动化选择可唯一确认的侧栏项。链接定位到会话，无法指定历史消息。遇到重名、项目折叠或协议不可用时，先确认已安装 Codex 桌面端，展开对应项目后在详情重试。

## 数据来源与隐私

Disland 每两秒检查一次本机普通会话，仅从 `session_index.jsonl` 取名称，从 `sessions` 下的 `rollout-*.jsonl` 取任务事件。归档和已识别的子代理会话会被排除。不会读取凭据、回写 Codex 或启动额外的 Codex 服务。未设置开机启动、系统服务或全局快捷键。

| 位置 | 默认路径 | 自定义方式 |
| --- | --- | --- |
| Codex 数据 | `%USERPROFILE%\.codex` | 将 `CODEX_HOME` 指向含有 `sessions` 的绝对目录 |
| Disland 数据 | `%LOCALAPPDATA%\Disland` | 将 `DISLAND_DATA_DIR` 指向独立、可写的绝对目录，与 Codex 数据分开 |

- `state.json` 保存`language` 语言偏好（`system`、`zh-CN` 或 `en`）、小猫开关、首次连接时间和阅读标记。同级 `WebView2` 保存界面运行数据。旧配置缺少语言字段时默认跟随系统。Disland 的阅读状态与 Codex 独立。
- 任务只显示标题、状态、用时或最近活动类别。无标题时显示「未命名任务」。界面不显示指令、模型回复或工具输出。**会话标题在桌面上可见**，分享屏幕前可从托盘退出。
- 新一轮开始后计时重置，只有明确的完成、失败或中断事件才会结束。若 Codex 异常退出且没有写入终态，任务可能持续显示进行中。蓝点每 2.4 秒呼吸一次，频率与进度无关，离线时静止。

### 常见问题

| 现象 | 处理办法 |
| --- | --- |
| 没有看到任务 | 确认 Codex 已写入本地会话，检查运行账户和 `CODEX_HOME`。只有已读结果时请打开「更多」 |
| 状态暂不可用或部分任务读取失败 | 查看速览中的上次同步时间，检查目录及读取权限，点「重试」。数据恢复后自动更新。本地日志格式可能随 Codex 版本变化 |
| 本地状态未保存 | 检查数据目录权限和剩余空间。更改在本次运行中仍然有效。若配置损坏，程序会保留原文件，请退出并备份后再处理 |
| 找不到语言选项 | 先核对正在运行的版本，退出旧进程再启动支持双语的构建。切换安装向导的语言不会修改客户端偏好 |

## 从源码构建

Windows x64 需要 Rust 1.92 或更高版本的 MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。普通构建依赖 Visual C++ x64 运行库及 WebView2，安装版静态链接 Visual C++ 运行库。在仓库根目录用 PowerShell 运行以下命令。

```powershell
cargo build --release --locked
.\target\release\disland.exe
```

界面和两种语言的文案随程序编译，可单独复制 `target\release\disland.exe`。以下只读诊断仅输出连接状态和统计量，不展示标题、路径或会话标识，也不创建阅读基线。退出码 `0` 表示正常，`1` 表示目录、扫描或配置异常。

```powershell
.\target\release\disland.exe --check | Out-String
$LASTEXITCODE
```

### Windows 安装包

另需 PowerShell 7.4+ 和 [Inno Setup 7](https://jrsoftware.org/isdl.php)（已验证 7.1.1，包含简体中文语言文件）。若编译器未安装在默认目录，打包命令可追加 `-Iscc '完整路径\ISCC.exe'`。

```powershell
pwsh -NoProfile -File .\scripts\build-installer.ps1
pwsh -NoProfile -File .\scripts\test-installer.ps1
```

[打包脚本](./scripts/build-installer.ps1)从程序资源读取版本，调用 [Inno Setup 脚本](./scripts/disland.iss)，输出 `target\installer\<版本>\Disland-<版本>-windows-x64-setup.exe` 和同目录的 `SHA256SUMS.txt`。

[安装测试](./scripts/test-installer.ps1)需使用未安装 Disland 的测试账户，会临时写入当前用户的开始菜单和 Windows 卸载列表。检测到现有安装或同名快捷方式时会停止。它会验证校验值、中文安装、英文重复安装、快捷方式、只读诊断、卸载和配置保留。手动验证升级时，先安装前一版本，再退出并运行新安装包，确认版本和阅读状态。

## 验证

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
pwsh -NoProfile -File .\scripts\test-windows.ps1 -Capture
```

[窗口回归](./scripts/test-windows.ps1)需要 PowerShell 7.4+、交互桌面和至少 800 × 540 逻辑像素的主屏工作区。脚本使用独立模拟会话，测试收展、焦点、鼠标穿透、语言、筛选、续跑、问候、无效链接、已读持久化及退出。运行时请勿切换前台窗口。去掉 `-Capture` 可跳过截图，默认截图目录为 `target\windows-smoke`。

手动检查时，切换中英文后核对托盘勾选、时间和错误提示，重启确认选择保留。在其他应用输入时等待任务完成，确认焦点不变。进入和退出全屏，在不同缩放的显示器间切换，检查顶部居中、挂绳位置和圆角外点穿。休眠恢复后确认任务继续更新，退出后确认原位置可点击。真实跳转仅用有权查看的会话测试。

### 界面测试与 README 配图

可选的[界面测试](./scripts/test-bilingual-ui.cjs)使用 Node.js、已安装的 Microsoft Edge 和 Playwright Core。测试依赖仅装在 `target` 下。第二条命令检查两种语言、用时、筛选、焦点和窄屏布局。第三条命令会用模拟任务覆盖两套共 12 张 PNG，仅在需要更新配图时运行。

```powershell
npm install --prefix .\target\ui-tools --ignore-scripts --no-package-lock --no-save --no-audit --no-fund playwright-core@1.60.0
node .\scripts\test-bilingual-ui.cjs
node .\scripts\test-bilingual-ui.cjs --update-images
```

## 参与开发

阅读[协作规范](./AGENTS.md)、[客户端架构](./docs/architecture.md)和 [PR 模板](./.github/pull_request_template.md)。日常开发从 `dev` 开分支，向 `dev` 提交 PR。所有提交的改动统一追加到 [CHANGELOG.md](./CHANGELOG.md) 的「未发布」下。发布时从 `dev` 向 `release` 提交 PR，合入后基于确认的 `release` 提交重新构建和测试。

```powershell
git clone --branch dev https://github.com/huaxiaojilzg/Disland.git
Set-Location -LiteralPath .\Disland
git status --short --branch
git switch -c docs/prototype-scope
```

[黑猫交互方案](./docs/design/cat-island/index.html)提供可操作的桌面示例。[Codex 原型](./docs/design/island-concepts/codex/README.md)和[多场景概念稿](./docs/design/island-concepts/README.md)保留早期设计，音乐和 Wi-Fi 仅为概念展示。

## 许可证

[MIT](./LICENSE)
