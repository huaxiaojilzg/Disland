# Disland

Disland 是一个用 Rust 编写的 Windows 桌面灵动岛。它紧贴屏幕工作区顶边，显示本机 Codex 任务的标题、状态和计时。点击常驻条任意位置或下拉小猫展开速览，再点标题回到会话。正常刷新不会抢走焦点。

![黑猫值班，收起时显示一条未读和两条进行中任务](./docs/design/cat-island/compact.png)

![拉动小猫展开三列任务速览](./docs/design/cat-island/overview.png)

上图来自复用客户端界面的[离线交互方案](./docs/design/cat-island/index.html)。在本地用浏览器打开，可试用拉绳、续跑、已读和完成问候。也可以查看[更多列表](./docs/design/cat-island/more.png)、[任务详情](./docs/design/cat-island/detail.png)、[灵动岛设置](./docs/design/cat-island/settings.png)和[完成问候](./docs/design/cat-island/greeting.png)。示例均使用模拟任务。

## 快速开始

### 安装 Windows x64 版

1. 前往 [GitHub Releases](https://github.com/huaxiaojilzg/Disland/releases/latest)，在 **Assets** 中下载文件名以 `-windows-x64-setup.exe` 结尾的安装程序。首次发布的 v0.2.6 未做代码签名，Windows 可能提示发布者未知。可用下方命令核对下载文件与同版 `SHA256SUMS.txt` 中的 SHA-256。
2. 如果正在使用旧版，请先从系统托盘退出 Disland。双击安装程序，按向导完成安装。默认安装到当前用户的 `%LOCALAPPDATA%\Programs\Disland`，会创建开始菜单入口，可选桌面快捷方式。安装程序不申请管理员权限，已静态链接 Visual C++ 运行库。缺少 [Microsoft Edge WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/#download)时，按提示从微软安装常青版运行时，再重新运行安装程序。
3. 从开始菜单启动 Disland，用同一个 Windows 用户打开 Codex。无需输入 API 密钥或安装 Node.js。点击屏幕顶部的黑色常驻条展开任务。

在下载目录中用 PowerShell 校验 v0.2.6 安装包，结果应与同版校验文件中的值一致。

```powershell
Get-FileHash -Algorithm SHA256 .\Disland-0.2.6-windows-x64-setup.exe
```

**升级与卸载**　退出 Disland 后运行新版安装程序即可升级。需要卸载时，在 Windows「设置 → 应用」中找到 Disland 并选择「卸载」。升级和卸载都会保留本地阅读记录、偏好和 WebView2 数据，不修改 Codex 会话。若需回退，请先卸载新版再运行旧版。原有免安装版可继续使用，切换时先退出旧进程。

### 常用操作

| 位置 | 用法 |
| --- | --- |
| 收起的常驻条 | 呼吸蓝点表示进行中，常亮绿点表示未读。点任意位置或按 Enter、空格展开速览。整条只有一个按钮，展开时保留未读 |
| 拉绳小猫 | 点按切换收展，向下拉至少 32 个逻辑像素展开，向上推至少 32 个逻辑像素收起。短拉后松手会回弹，按 Esc 可取消拖动。也可以用 Tab 选中后按 Enter 或空格 |
| 任务速览 | 展开后点标题打开会话，点状态或摘要看详情，右上角「更多」进入列表。最多三列。最新未读优先，接下来是进行中任务，有空位再补其余未读。同一会话最多占一列 |
| 更多 | 用分段控件切换全部、未读或进行中，已读结果留在全部。返回时保留筛选和滚动位置 |
| 灵动岛设置 | 在速览或「更多」点右上角的齿轮，也可从右键菜单打开。点整行或用键盘切换拉绳和完成问候。开关与托盘同步，按 Esc 回到上一页 |
| 任务详情 | 点摘要、状态或时间进入详情。打开已结束的任务会自动标为已读。正在查看的任务刚完成时，点「已完成」确认查看。点「标为未读」后，只有手动「标为已读」才会清掉提醒 |
| 收起 | 右上角箭头或切换到其他窗口直接收起，Esc 逐级返回 |
| 系统托盘 | 单击图标切换收展，右键图标或岛内空白处可分别开关拉绳和问候，选择显示器、刷新或退出。F5 也可刷新 |

启动时默认收起，位于主屏工作区顶部正中。若系统任务栏在顶部，窗口紧贴它的下沿。全屏应用覆盖当前显示器时自动避让。再次启动同一数据目录下的客户端会展开已有窗口。显示器选择在本次运行期间有效，拉绳与问候开关、阅读状态会保存。没有设置开机启动、全局快捷键或系统服务。

**黑猫值班**　只提供这一款主题。只有收起条使用纯黑底（`#000000`）。展开速览、列表、详情、设置和短暂问候使用石墨灰底（`#1C1C1E`），内容集中在稍亮的分组（`#2C2C2E`）中。所有视图保留平直顶边和连续曲率下圆角。蓝绿猫眼与爪印呼应托盘图标。升级时自动忽略旧主题名，保留阅读记录和两个开关。默认显示拉绳小猫，收起时观察到任务成功完成会静音跑来挥爪约两秒，多条完成提示合并。全屏、启动回放、断线恢复、执行失败和中断不会触发问候。系统开启减少动态效果时使用静态提示。「显示拉绳小猫」和「完成时小猫问候」可分别关闭。

**任务状态**　常驻条、速览、更多和详情里的[蓝点同步呼吸](./docs/design/cat-island/status-breathing.gif)，每 2.4 秒一轮。详情显示已用时间，呼吸速度与进度无关。没有进行中的任务、数据源离线或系统开启减少动态效果时，蓝点保持静止。未读绿点和已读对勾始终静止。

**打开会话**　展开后点速览、列表或详情中的任务标题，也可以点详情里的「在 Codex 打开」。程序从当前任务生成[官方本地会话链接](https://learn.chatgpt.com/docs/app/commands)，经 Windows 唤起桌面客户端。如果客户端停在原页面，Disland 会核对官方应用身份和前台窗口，尝试通过 UI 自动化选择能唯一确认的侧栏项。若项目折叠、标题重名或协议不可用，可能无法确认跳转。展开对应项目后可在本地详情重试。链接定位到会话，不指定历史消息。点击已结束的任务即视为已查看，即使跳转未成功也一样。手动保留的未读例外。

## 任务从哪里来

- 默认每 2 秒检查一次 `%USERPROFILE%\.codex`。设置 `CODEX_HOME` 可指定其他绝对路径，指向包含 `sessions` 的目录。只读 `session_index.jsonl` 和 `sessions` 下的 `rollout-*.jsonl`。不读凭据，不回写 Codex，不启动额外的 Codex 服务。
- 名称取自会话索引，缺失时显示「未命名任务」。正在执行时显示最近的事件类型，结束后显示结果状态和日志提供的用时。界面不显示指令、模型回复或工具输出。标题会显示在桌面上，分享屏幕时可从托盘退出。
- 首次连接前已结束的结果默认为已读。每个会话只展示最新一轮。再次发消息并收到新轮次开始事件后恢复「进行中」，计时重新开始。手动保留的旧轮次单独显示在「更多」中，带「历史」前缀，直到手动标为已读。只有明确的完成、失败或中断事件才结束计时。如果 Codex 异常退出且没有写入终态，可能继续显示进行中，直到该会话出现新一轮执行。
- 列表只覆盖本地可见的普通会话，排除归档和已识别的子代理。未读仅属于 Disland，与 Codex 内的阅读状态独立。日志格式可能随 Codex 版本变化。Wi-Fi 和音乐仍在[多场景概念稿](./docs/design/island-concepts/README.md)中。
- 默认把两个小猫开关、首次连接时间和阅读标记保存在 `%LOCALAPPDATA%\Disland\state.json`，同级 `WebView2` 用作界面运行时目录。可以用 `DISLAND_DATA_DIR` 指定独立的可写绝对路径。请将它与 Codex 目录分开。

**读取问题**　如果出现「状态暂不可用」或「部分任务读取失败」，可打开速览查看上次同步时间。确认 Codex 已写入本地会话，检查运行用户、目录和文件权限，点击「重试」。数据恢复后自动更新。若提示「本地状态未保存」，检查数据目录权限和剩余空间。配置损坏时原文件会保留，退出后先备份再处理。

## 从源码构建

在 Windows x64 上准备 Rust 1.92 或更高版本的 MSVC 工具链、Visual Studio C++ 生成工具和 Windows SDK。以下普通构建使用动态链接的 Visual C++ x64 运行库和 WebView2。在仓库根目录用 PowerShell 运行以下命令。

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

## 构建 Windows 安装包

另需 PowerShell 7.4+ 和 [Inno Setup 7](https://jrsoftware.org/isdl.php)（验证版本为 7.1.1，包含简体中文语言文件）。在仓库根目录执行下面的命令。如果编译器未安装在默认目录，可在命令末尾加 `-Iscc '完整路径\ISCC.exe'`。

```powershell
pwsh -NoProfile -File .\scripts\build-installer.ps1
pwsh -NoProfile -File .\scripts\test-installer.ps1
```

[打包脚本](./scripts/build-installer.ps1)从锁定的依赖构建静态链接 VC 运行库的 x64 程序，从程序版本资源读取版本号，再调用 [Inno Setup 脚本](./scripts/disland.iss)。产物为 `target\installer\<版本>\Disland-<版本>-windows-x64-setup.exe` 和同目录的 `SHA256SUMS.txt`。正式发布在确认的 `release` 提交上重新构建并测试，将这两个文件上传到同版 GitHub Release。

[安装测试](./scripts/test-installer.ps1)会临时写入当前用户的开始菜单和 Windows 卸载列表，需在未安装 Disland 的测试账户中运行。检测到现有安装或同名快捷方式时会停止。脚本在 `target` 下隔离程序和模拟数据，检查校验值、安装、重复安装、快捷方式、诊断、卸载和配置保留。手动验证升级时，先安装前一版本，退出客户端后运行新包，核对版本和阅读状态，再从系统设置卸载。

## 验证

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
pwsh -NoProfile -File .\scripts\test-windows.ps1 -Capture
```

最后一条命令需要 PowerShell 7.4+ 和有交互桌面的 Windows，主屏可用区域至少 800 × 540 逻辑像素。脚本在 `target` 下创建隔离的模拟会话，通过窗口消息和 Windows UI 自动化操作发布版，覆盖单实例、快速拖动、鼠标穿透、筛选、同会话续跑、完成问候、无效链接、已读持久化及退出。运行时请勿切换前台窗口或操作测试岛。可去掉 `-Capture` 跳过截图，截图默认写入 `target\windows-smoke`。真实跳转另用有权查看的会话检查，测试脚本不会打开真实对话。

手动复核时，在其他程序中持续打字并等待任务完成，确认焦点保持。从列表进入设置，分别开关两项，再返回核对筛选、滚动位置和未读数。用浅色桌面背景反复快速下拉、上推、拖出猫身再拉回，确认猫脸与绳子完整，归位后可点穿下方空白。展开后切到其他窗口，再进入和退出全屏。双屏环境通过右键菜单切换到不同缩放的显示器，确认顶部居中、下圆角外可点击。休眠后恢复，确认任务刷新，托盘退出后原位置可正常点击。

## 参与开发

先读 [协作规范](./AGENTS.md)，确认任务范围和负责文件。**所有改动统一记录在 [CHANGELOG.md](./CHANGELOG.md)**，包括文档、测试和配置。无需新建记录文件。

日常开发和集成使用 `dev`。独立任务从 `dev` 开分支，完成后向 `dev` 提交 Pull Request（PR）。准备正式发布时，验证通过后从 `dev` 向 `release` 提交 PR，合入后从 `release` 构建正式版本。

下面用 PowerShell 演示如何从新克隆的仓库开始一项文档任务。已有本地仓库时，先检查当前分支和未提交的改动。

```powershell
git clone --branch dev https://github.com/huaxiaojilzg/Disland.git
Set-Location -LiteralPath .\Disland
git status --short --branch
git switch -c docs/prototype-scope
```

修改文档后，在 `CHANGELOG.md` 的「未发布」下找到当天日期，追加提交标题、改动说明和验证结果，与文档一起提交。示例提交信息为 `docs(readme): 补充原型验收场景`。

## 仓库导航

| 入口 | 用途 |
| --- | --- |
| [客户端架构](./docs/architecture.md) | 采集、任务状态、Win32 外壳和界面之间的分工及验收步骤 |
| [黑猫值班 · 交互与开发方案](./docs/design/cat-island/index.html) | 在本地浏览器中打开，可试用拉绳、问候、续跑和未读。包含圆角及快拉对照、设计依据与后续任务 |
| [Codex 任务原型](./docs/design/island-concepts/codex/README.md) | 原型图、离线交互预览和展示规则 |
| [AGENTS.md](./AGENTS.md) | 分工、Git 提交、验证和合并规范 |
| [CHANGELOG.md](./CHANGELOG.md) | 追加提交记录，查阅历史改动和发布版本 |
| [PR 模板](./.github/pull_request_template.md) | 提交评审前逐项检查 |

## 许可证

本项目采用 [MIT 许可证](./LICENSE)。
