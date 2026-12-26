# Disland

**简体中文** · [English](./README.en.md)　｜　[下载 Windows x64 版](https://github.com/huaxiaojilzg/Disland/releases/latest) · [更新记录](./CHANGELOG.md)

Disland 把本机 Codex 任务放在 Windows 屏幕顶边。蓝点表示进行中，绿点表示未读，空心黄圈表示待确认。默认隐藏任务标题。点常驻条展开速览，点任务看本轮结果。标题可见时，点独立的「在 Codex 打开」按钮回到会话。后台刷新和完成问候都不会抢走输入焦点。

![任务速览中，一项任务已完成，另两项正在更新文件和执行命令](./docs/design/cat-island/overview.png)

[收起的常驻条](./docs/design/cat-island/compact.png) · [全部任务](./docs/design/cat-island/more.png) · [任务详情](./docs/design/cat-island/detail.png) · [完成问候](./docs/design/cat-island/greeting.png) · [蓝点动效](./docs/design/cat-island/status-breathing.gif)

上图和各视图截图使用[离线演示](./docs/design/cat-island/index.html)中的模拟任务，已选择显示标题。下载源码后用浏览器打开该页面，即可试用拉绳、同一会话再次运行、阅读标记、隐私设置和语言切换。

> **v0.4.0 · Windows x64 兼容版**　新增[截图、标注与贴图](#截图与贴图)、[系统状态提醒](./docs/design/cat-island/system.png)、中英文切换和任务标题隐私设置。本版未签名，不包含 Windows 应用身份包。部分系统只能定时同步通知，或无法读取通知。任务、截图和系统状态提醒可独立使用。

## 安装与启动

1. 在 [GitHub Releases](https://github.com/huaxiaojilzg/Disland/releases/latest) 的 **Assets** 下载以 `-windows-x64-setup.exe` 结尾的安装程序和同版 `SHA256SUMS.txt`。v0.4.0 未做代码签名，Windows 可能提示发布者未知。可在下载目录用 PowerShell 计算 SHA-256，与校验文件中的值比对。
2. 如果已有 Disland 在运行，先保存需要保留的贴图，再从托盘退出。双击安装程序，按向导完成安装。默认安装到 `%LOCALAPPDATA%\Programs\Disland`，创建开始菜单入口，桌面快捷方式可选。无需管理员权限。若缺少 [Microsoft Edge WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/#download)，请先安装常青版运行时再重试。
3. 从开始菜单启动 Disland，用同一 Windows 账户打开 Codex。无需 API 密钥或 Node.js。首次展开时选「仅显示数量」「显示标题」或「体验示例」。升级后若旧配置没有标题偏好，也需重新选择。首次连接前已结束的任务默认已读，可在「更多 → 全部」查看。

在下载目录中运行以下命令，确认输出与 `SHA256SUMS.txt` 中的校验值一致。

```powershell
Get-FileHash -Algorithm SHA256 .\Disland-0.4.0-windows-x64-setup.exe
```

**升级与卸载**　退出后运行新安装包即可升级。要卸载，请打开 Windows「设置 → 应用」，找到 Disland 并选择「卸载」。升级和卸载均保留本地偏好、阅读记录和 WebView2 数据。回退时先卸载新版，再安装旧版。使用免安装版时也请先退出旧进程。

## 语言、标题和小猫设置

展开常驻条，点右上角齿轮进入 **灵动岛设置**。也可以右键托盘图标或岛内空白处，直接选择 **语言 → 简体中文 / English**。如果当前是英文界面，入口为 **Island settings → Language**。

![灵动岛设置中可以选择跟随系统、简体中文或 English，并独立开关拉绳和完成问候](./docs/design/cat-island/settings.png)

| 设置 | 默认值 | 使用方式 |
| --- | --- | --- |
| 界面语言 | 跟随系统 | Windows 显示语言为中文时使用简体中文，其余使用英文。可随时改为固定语言。界面、时间、提示和托盘菜单立即更新，保留原始会话标题、筛选和阅读标记 |
| 显示任务标题 | 关闭 | 常驻条只显示状态和数量。列表与详情中，同一轮任务在本次运行内保持同一编号，排序、筛选和标读都不改变编号。点「临时查看标题」只在当前页显示，离开页面、失焦或收起时自动隐藏。右键托盘选「立即隐藏任务标题」可随时关闭 |
| 显示拉绳小猫 | 开启 | 点按小猫切换收展。下拉至少 32 个逻辑像素展开，上推同样距离收起。短拉后松手回弹，Esc 取消。关闭后仍可点常驻条 |
| 完成时小猫问候 | 开启 | 收起时观察到任务成功完成，小猫会静音挥爪约两秒。连续完成合并提示。全屏、启动回放、断线恢复、失败和中断时跳过 |
| 显示器 | 主屏 | 多屏时从右键菜单选择，限本次运行。窗口贴合工作区顶边，避开顶部任务栏及当前屏幕的全屏应用 |

语言和两个小猫开关自动保存，重启继续生效。安装向导中的语言只用于安装过程。界面使用「黑猫值班」主题，收起时为纯黑，展开时为石墨灰。Windows 开启减少动态效果后，蓝点和问候会静态显示。

## 日常操作

| 操作 | 结果 |
| --- | --- |
| 点常驻条任意位置，或选中后按 Enter、空格 | 展开速览，保留未读。标题可见时最多三列，依次展示最新未读、进行中、其余未读和待确认，同一会话只占一列 |
| 点速览中的状态数量 | 直达对应列表。常驻条的感叹号可能提示未读的失败或中断，展开后可分别点数量查看，标题隐藏时也能用 |
| 点速览或列表中的标题、状态、计时或摘要 | 在岛内打开详情，将已结束的普通未读标为已读。在详情停留期间任务刚好结束，或跳转未确认时，可再点结果确认查看。执行结果始终单独显示 |
| 点「在 Codex 打开」 | 确认定位到会话后，将点击时已结束的普通未读标为已读。打不开或无法确认时保留提醒。标题已隐藏时，先点「临时查看标题」核对任务，再点「重试打开」。新一轮和手动保留的未读不受影响 |
| 在详情点「标为未读」 | 速览和列表显示「保留未读」，查看详情或跳转会话后仍保留，直到手动标为已读。新一轮开始后，旧提醒显示在「更多」里，带「历史」前缀 |
| 选择「更多」 | 按全部、未读、进行中或待确认筛选。已读结果留在全部。从详情或设置返回时保留筛选和滚动位置 |
| 在待确认详情点「从速览暂时隐藏」 | 点「查看已隐藏任务」直达隐藏列表，再进详情点「恢复速览」。有新进展或重启后自动恢复，不改写 Codex |
| 按 Esc、点向上箭头或切换窗口 | Esc 逐级返回，箭头和切换窗口直接收起。按 F5 可立即刷新 |
| 使用系统托盘 | 单击图标切换收展，右键打开菜单或退出。再次启动同一数据目录下的程序会展开现有窗口 |

**会话跳转**　Disland 根据本地任务生成[会话链接](https://learn.chatgpt.com/docs/app/commands)，通过 Windows 打开 Codex。程序会核对官方客户端、前台窗口和工具栏标题。日志部分可用时，仍可根据完整索引核对唯一标题。仅在任务数据正常时尝试选择可唯一确认的侧栏项。链接定位到会话，无法指定历史消息。遇到重名、项目折叠或协议不可用时，先确认已安装 Codex 桌面端，展开对应项目后在详情重试。

## 截图与贴图

从 v0.4.0 开始，安装后即可截图、标注和固定贴图，无需连接 Codex 或开启通知。离线演示只模拟设置。可查看[截图设置](./docs/design/cat-island/capture.png)、[标注示例](./docs/design/cat-island/capture-editor.png)和[贴图工具栏](./docs/design/cat-island/capture-pin.png)。

1. 右键托盘图标或岛内空白处，打开「截图与贴图」，选「区域或窗口截图」或「截取当前屏幕」。速览有空间时也会显示截图按钮。当前屏幕按触发时的鼠标位置确定。
2. 拖动框选，或单击高亮窗口。可以跨屏框选。截取的是当时屏幕上可见的像素，遮挡物也会入图。编辑时选区外始终保留半透明遮罩。拖动边框或八个控制点可以调整范围。方向键微调 1 像素，配合 Shift 移动 10 像素。
3. 悬停图标查看名称和快捷键。按 `V` 选择、`R` 画矩形、`A` 画箭头、`P` 用画笔、`T` 加文字、`N` 加编号。选择色块和大小样本，或在选区内滚动调节大小。用文字工具点回已有文字即可改字，Enter 确认，Shift + Enter 换行，Esc 放弃修改。
4. **敏感内容请用实色遮挡 `B`**。马赛克 `M` 只降低可读性。缩小选区时，移到选区外的遮挡和马赛克仍会显示。
5. 标注后仍可拖动外侧控制点扩大或缩小选区。按 `V` 后，拖动选区内空白处可移动选区，拖动标注可移动它，从选区外拖动可重新框选。标注跟随原图，扩大选区可以找回暂时裁掉的内容。复制、保存和固定只使用最终选区。要重新获取桌面画面，请点「重截」。
6. Delete 删除选中的标注，Ctrl + Z 撤销，Ctrl + Y 或 Ctrl + Shift + Z 重做。标注后的选区调整也可撤销。画布上按空格切换纯净预览。Tab 和 Shift + Tab 在按钮间移动，Enter 或空格执行当前按钮。Esc 逐步结束操作并取消截图。

| 操作 | 快捷键 | 结果 |
| --- | --- | --- |
| 复制 | Enter 或 Ctrl + C | 复制合成图。文字框内的 Ctrl + C 只复制所选文字 |
| 保存 | Ctrl + S | 选定 PNG 路径，取消后可继续编辑 |
| 固定 | Ctrl + T | 在桌面置顶显示，保留原像素。继续标注时更新原贴图 |

悬停贴图可继续标注、复制、保存、还原尺寸、调不透明度、锁定位置或关闭。拖动移动，滚轮缩放，Shift + 滚轮调不透明度。复制和保存始终使用原像素。右键可开启鼠标穿透。继续标注以合成图为底图，取消会保留原贴图。穿透后请从托盘选择「取消全部穿透」或按序号和尺寸定位。可隐藏、显示或关闭全部贴图。**退出会丢弃所有未保存贴图。**

在「灵动岛设置 → 截图与贴图」中选择无延时、3 秒或 5 秒，也可关闭速览入口。全局快捷键默认关闭，支持 Ctrl 或 Alt 搭配字母、数字、F1 至 F11，可加 Shift。例如 Ctrl + Shift + K。保留常用编辑组合键和 Alt + F4。注册冲突时原绑定继续有效，可随时关闭。

截图期间灵动岛和已有贴图隐藏，任务和通知继续更新，结束后不会补弹。截图只在主动操作时采集，图片和标注不进配置、诊断、网页或网络。固定不会自动复制或保存。默认请求 Windows [跳过剪贴板历史和云同步](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats)，其他剪贴板软件仍可能读取图片。共享屏幕前请隐藏贴图。

首版面向 SDR。受保护内容可能为空或无法截取，HDR 颜色可能有偏差。为方便反复调整选区，编辑期间会在内存中保留本次冻结的屏幕画面，原始像素合计最多 192 MiB。编辑和输出结束后释放。贴图只保留最终合成图，继续编辑时最多可扩大到这张图的原始范围。贴图最多 24 张，原始像素合计最多 128 MiB。超限后可缩小选区、关闭旧贴图或另存文件。

## 系统状态

从齿轮进入[系统状态](./docs/design/cat-island/system.png)，按需打开七项提醒，也可以全部开启或关闭。首次使用和从旧版升级时均默认关闭。系统状态独立于 Windows 通知授权。开关控制提醒，下方单列当前读数。例如，开启「麦克风静音提醒」时，麦克风仍可处于「当前未静音」状态。点击短暂提醒可直接回到这页。

![收起条下的模拟音量提醒](./docs/design/cat-island/volume.png)

| 开关 | 显示内容 |
| --- | --- |
| 输出音量 | 默认输出设备的音量百分比和静音状态，连续调整只更新同一条 |
| 麦克风静音 | 默认输入设备的系统静音开关。不会录音，也无法判断会议软件内的静音 |
| 电源连接 | 接入或断开外部电源，设备支持时显示电量和充电状态 |
| [低电量](./docs/design/cat-island/battery.png) | 使用电池时降至 20% 或以下提醒一次。接上电源或回升至 25% 后可以再次提醒 |
| 网络连接 | 默认网络的 Wi-Fi、以太网、移动网络、局域网或断网状态。不会读取 Wi-Fi 名称，同类型网络之间切换可能不提醒 |
| 蓝牙音频 | 显示经典蓝牙耳机、音箱等设备的连接数变化。无法枚举时，显示 Windows 报告的蓝牙开关状态。仅支持低功耗蓝牙的设备可能无法识别 |
| USB 设备 | USB 设备的接入、移除和更换。一个复合设备的多个功能不会分别计数 |

每次只显示一条提醒。低电量优先，其次是静音和音量、电源与连接变化、应用通知、任务完成问候。最多等待五条，等待超过 6.5 秒会过期。打开面板、拖动、全屏、初次读取和休眠恢复时不补弹。默认跟随系统请勿打扰，状态未知时静默更新。设备不可用时显示「当前不可用」，恢复时先读取当前值。

系统状态仅作展示，不修改音量、网络或设备设置，不保存读数、设备标识或历史记录。关闭最后一个来源后释放订阅并停止轮询。Windows 自己的音量浮层和横幅仍由系统控制。

## 数据来源与隐私

Disland 每两秒检查一次本机普通会话，仅从 `session_index.jsonl` 取名称，从 `sessions` 下的 `rollout-*.jsonl` 取任务事件。归档和已识别的子代理会话会被排除。不会读取凭据、回写 Codex 或启动额外的 Codex 服务。未设置开机启动或系统服务。截图快捷键仅在用户设置后注册。

| 位置 | 默认路径 | 自定义方式 |
| --- | --- | --- |
| Codex 数据 | `%USERPROFILE%\.codex` | 将 `CODEX_HOME` 指向含有 `sessions` 的绝对目录 |
| Disland 数据 | `%LOCALAPPDATA%\Disland` | 将 `DISLAND_DATA_DIR` 指向独立、可写的绝对目录，与 Codex 数据分开 |

- `state.json` 保存 `show_titles` 标题偏好、`language` 语言偏好（`system`、`zh-CN` 或 `en`）、`capture` 截图偏好、小猫开关、系统状态开关、通知偏好与应用标识摘要、首次连接时间和阅读标记。同级 `WebView2` 保存界面运行数据。旧配置缺少语言字段时默认跟随系统。Disland 的阅读状态与 Codex 独立。
- 任务只显示标题、状态、用时或最近活动类别，缺少名称时使用「未命名任务」。不展示指令、模型回复或工具输出。显示标题的授权只在正常退出时保存，异常退出或保存失败时优先隐藏。投屏前可从托盘立即隐藏任务标题，并在通知设置里单独关闭消息预览。
- 新一轮开始后计时重置。只有明确的完成、失败或中断才算结束。**30 分钟没有有效进展**或终态无法识别时显示「待确认」，可查看最近活动时间，不触发成功问候。新进展、迟到的结果或新一轮会更新状态。蓝点每 2.4 秒呼吸一次，频率与进度无关，离线时静止。

### 首次连接与本地恢复

- 空目录表示已经连上，尚未生成记录。可在 Codex 开始任务，或点「体验示例 → 模拟完成 → 查看示例结果」打开模拟详情。退出或收到真实任务更新时返回原入口。示例不打开 Codex，不写入阅读记录。仅有历史时显示「已连接，暂无新结果」。
- 同步中断时，速览会标注「上次同步的任务」。用同一 Windows 账户打开 Codex，开始任务后点「重试」。仍无法同步时，点「诊断」核对目录和权限。
- 打开「灵动岛设置 → 本地诊断与恢复」，分别查看会话目录、标题索引、日志格式和本地配置。修复后点「重新检查」。半行记录会等写完再读。单行超过 2 MiB 的事件会跳过并在诊断中计数，不单独触发感叹号。坏行和未知状态仍会提醒。缺少标题索引不影响任务状态。点「预览诊断摘要」可先检查内容，再选择是否复制。摘要仅包含版本、平台、状态和数量。
- 「备份并重置」经确认后先把当前文件原样保存在数据目录的 `backups` 文件夹，再清除阅读标记、重置小猫偏好并将已有结果归入已读历史。备份失败会停止操作。「还原备份」会先保留当前文件，再采用最近一份可解析的备份。两种操作均隐藏标题，保留当前语言、通知、系统状态和截图设置，不改动 Codex。处理期间请等待结果，先前发起的跳转不会把还原的任务标为已读。备份可能包含会话标识，请留在本机。兼容配置中的其他扩展设置会沿用当前文件中的值。遇到不支持的配置版本时会停止自动写入。

## Windows 通知

> **兼容版说明**　v0.4.0 安装包不注册 Windows 应用身份。若系统提示无法接入，仍可使用任务、截图和系统状态提醒。以下步骤适用于能够获得通知访问权限的环境。

![两条模拟消息合并成一条提醒](./docs/design/cat-island/alert.png)

1. 展开速览，点「通知」进入[通知中心](./docs/design/cat-island/inbox.png)。也可以从齿轮进入「Windows 通知」。
2. 接入默认关闭。先核对预览偏好，再开启「接入 Windows 通知」。重新接入会沿用上次选择，可提前关闭「显示标题和正文」。等待 Windows 授权时可点「取消接入」停止本次连接，系统权限仍由 Windows 管理。
3. Windows 授权覆盖当前用户的应用通知，应用筛选在本机进行。在[通知设置](./docs/design/cat-island/preferences.png)中点「管理应用」选择默认接收或仅接收选中的来源。应用列表来自本次接入期间出现过的通知。未选择任何来源时，可从通知中心点「选择应用」。
4. 新通知在收起条下短暂显示，可选 2、4、6、8 秒，点提醒进入通知中心。同一应用可以合并显示。展开操作、全屏覆盖、首次接入和休眠恢复时不补弹历史消息。「跟随系统请勿打扰」默认开启，系统状态未知时只更新列表和数量。
5. 默认只显示来源、计数和时间。打开隐藏内容的详情保留未读。点「只查看这一条」显示文字后才标读，离开或失焦时自动隐藏，不影响其他预览。开启全局预览后，打开有文字的详情即标读。「标为已读」和「全部已读」只影响本次运行的岛内计数。
6. 先核对文字，再点「从 Windows 删除」并确认。失败提示跟随原通知。没有文字可核对时，请在 Windows 通知中心处理。Windows 已清除的消息会随同步移除。

**隐私与边界**　仅同步 [Windows 通知侦听器](https://learn.microsoft.com/zh-cn/windows/apps/develop/notifications/app-notifications/notification-listener)提供的当前应用通知。自绘弹窗和安全桌面不在范围内。通知标题、正文、应用图标与查看状态仅在内存中处理，无需上传。保存的设置包括提醒偏好和筛选用的应用标识摘要。关闭接入后清空列表并停止监听。若要撤回系统权限，在 Windows 的「隐私和安全性 → 通知」中操作。授权被拒或撤销后需手动重新开启。

**系统兼容**　Windows 10 2004 及以上支持本项目使用的轻量身份包。用户级注册失败时保留 Codex 功能。未注册身份的构建可能只支持定时读取，也可能拿不到通知。「实时同步」表示事件订阅成功，「定时同步」表示已连接，约每 2 秒读取一次。F5 可重新读取。系统横幅由 Windows 控制，Disland 不会替你关闭。若有重复提示，可在「系统 → 通知」中单独关闭某个应用的横幅，保留其通知中心记录。

### 常见问题

| 现象 | 处理办法 |
| --- | --- |
| 没有看到任务 | 确认 Codex 已写入本地会话，检查运行账户和 `CODEX_HOME`。只有已读结果时请打开「更多」 |
| 会话目录不可读、缺少索引或日志异常 | 核对同一 Windows 账户下的 `sessions`、`session_index.jsonl` 和读取权限。速览中可查看上次同步时间并重试。日志格式异常时核对 Codex 版本 |
| 本地状态未保存 | 检查数据目录权限、文件占用和磁盘空间。配置损坏或版本过新时停止覆盖，修复原文件后重试，或在本地诊断中备份并重置 |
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

[打包脚本](./scripts/build-installer.ps1)构建静态链接 VC 运行库的 x64 程序，再调用 [Inno Setup](./scripts/disland.iss)。三个模式使用不同的输出目录，每个目录按版本保存安装包和 `SHA256SUMS.txt`。本地模式仅用于验证。v0.4.0 是一次性例外，经维护者确认，使用 `Local` 构建并发布不含身份包的未签名兼容版。后续版本仍须使用 `Signed`。

| 模式 | 目录 | 用途 |
| --- | --- | --- |
| `Local`（默认） | `target\installer` | 无身份包，验证原有安装与基础功能 |
| `IdentityTest` | `target\identity-test` | 用 SDK 生成轻量包并检查内外清单、图标、安装和无签名时的降级。不导入证书，不授予通知权限 |
| `Signed` | `target\signed` | 正式候选，要求当前用户个人证书存储中有可信代码签名证书及可用私钥，验证证书和时间戳 |

```powershell
pwsh -NoProfile -File .\scripts\build-installer.ps1 -Mode IdentityTest
pwsh -NoProfile -File .\scripts\test-installer.ps1 -Mode IdentityTest
# 正式构建使用证书指纹，不把证书或密钥放入仓库。可用 -Timestamp 指定时间戳服务器。
pwsh -NoProfile -File .\scripts\build-installer.ps1 -Mode Signed -SigningThumbprint $env:DISLAND_SIGNING_THUMBPRINT
pwsh -NoProfile -File .\scripts\test-installer.ps1 -Mode Signed
```

签名包使用 [Windows 外部位置打包](https://learn.microsoft.com/zh-cn/windows/apps/dev-tools/winapp-cli/guides/sparse)，由 [身份包构建脚本](./scripts/build-identity.ps1) 生成并嵌入匹配的标识。[注册脚本](./scripts/identity.ps1) 通过系统自带的 Windows PowerShell 为当前用户注册、升级或注销。`disland.exe --check-identity` 返回 0 表示进程具有 Disland 包身份，返回 1 表示缺少身份。此检查不会启动窗口、读取通知或请求权限。所有发布均须从确认后的 `release` 提交重建、复测。签名版仅上传 `target\signed\<版本>` 下经过验证的安装包和校验文件。

[安装测试](./scripts/test-installer.ps1)需使用未安装 Disland 的测试账户，会临时写入当前用户的开始菜单和 Windows 卸载列表。检测到现有安装或同名快捷方式时会停止。它会验证校验值、中文安装、英文重复安装、快捷方式、只读诊断、卸载和配置保留。手动验证升级时，先安装前一版本，再退出并运行新安装包，确认版本和阅读状态。

可给安装测试增加 `-PreviousInstaller` 并传入旧安装包的完整路径，保留同目录的 `SHA256SUMS.txt`，检查覆盖升级。追加 `-WindowSmoke` 会在重复安装前直接从安装目录启动程序，用独立模拟数据执行窗口回归并截图。

## 验证

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
pwsh -NoProfile -File .\scripts\test-check.ps1
pwsh -NoProfile -File .\scripts\test-windows.ps1 -Capture
```

[只读诊断回归](./scripts/test-check.ps1)使用临时目录检查空目录、离线、缺索引、未知终态、半行、损坏配置和脱敏输出。

[窗口回归](./scripts/test-windows.ps1)需要 PowerShell 7.4+、交互桌面和至少 800 × 540 逻辑像素的主屏工作区。脚本使用独立模拟会话，测试首次引导、示例隔离、标题隐藏、待确认与恢复、备份还原、收展、焦点、鼠标穿透、语言、关闭接入时的通知偏好、截图偏好及系统状态的启用与停用、筛选、续跑、问候、无效链接、已读持久化及退出。运行时请勿切换前台窗口。去掉 `-Capture` 可跳过截图，默认截图目录为 `target\windows-smoke`。追加 `-ProductOnly` 可单跑首次连接和恢复流程。`-PostClicks` 仅向测试进程窗口投递点击，可在隔离的 Win32 桌面使用。此模式还检查托盘一键隐藏。

[只读设备检查](./src/desktop/system.rs)单独运行，覆盖采集、重新订阅和关闭。仅输出各来源能否读取及经典蓝牙不可用时的开关状态。窗口回归也会在隔离配置中短暂开启系统状态。两者都不会调音量、录音、切换网络或请求通知权限。

```powershell
cargo test --locked read_only_sensors -- --ignored --nocapture
```

**实机通知与系统状态**　仅在已允许通知访问的交互桌面上单独运行。脚本使用隔离配置，检查七项系统状态，临时注册当前用户的测试发送方并发送一条静音 Windows 通知。仅接收该来源，全局预览保持关闭。检查角标、隐藏时保留未读、单条查看后标读、取消删除与再次隐藏，核对测试文字后确认删除并清理注册项。若需保存窗口截图，追加 `-Capture`，截图包含当时的设备状态。

```powershell
pwsh -NoProfile -File .\scripts\test-windows.ps1 -LiveSignals
```

在有相应设备的测试机上，分别验证连续调音量、扬声器和麦克风静音、接电拔电、低电量、联网断网、蓝牙耳机和 USB 插拔。确认展开时只更新状态，关闭某一项后不再提醒，再开启不会重播。

手动检查时，切换中英文后核对托盘勾选、时间和错误提示，重启确认选择保留。在其他应用输入时等待任务完成，确认焦点不变。进入和退出全屏，在不同缩放的显示器间切换，检查顶部居中、挂绳位置和圆角外点穿。休眠恢复后确认任务继续更新，退出后确认原位置可点击。真实跳转仅用有权查看的会话测试。

### 截图回归

运行下列[原生测试](./src/desktop/capture/tests.rs)会新建非活动桌面，使用合成画面检查编辑、合成、贴图、焦点与资源释放。结果写入 `target\capture-fixture`。无法创建私有窗口站时，跳过实际剪贴板写入。Release 模式用模拟单屏 1080p 和双屏 4K 各重复 100 轮，计时只覆盖从内存位图拷贝到编辑器绘制，不含真实桌面取图和前台激活。

```powershell
cargo test --release --locked native_capture_fixture -- --ignored --nocapture
```

在**没有敏感信息的交互桌面**上可另跑[实机测试](./src/desktop/capture/tests/interactive.rs)。它短暂显示并读取测试画面，核对标注前后和拖动时的遮罩、扩大选区后恢复的原图、选区外的实色遮挡及最终贴图的实际像素，仅将匹配测试图的选区写入 `target\capture-fixture\desktop-标注.png`。运行时请勿遮住测试图。默认不改剪贴板。仅在可清空的测试环境中另设 `DISLAND_LIVE_COPY=replace`，这会**覆盖当前剪贴板**。

```powershell
$env:DISLAND_LIVE_CAPTURE = '1'
try { cargo test --release --locked live_desktop_capture -- --ignored --nocapture }
finally { Remove-Item -LiteralPath Env:DISLAND_LIVE_CAPTURE }
```

普通窗口回归的 `-Capture` 只留存测试窗口图。**仅在已清空敏感内容的交互测试桌面**，单独运行 `pwsh -NoProfile -File .\scripts\test-windows.ps1 -ScreenshotFlow`。它会读取当前桌面，验证速览入口、框选、矩形标注后扩大选区、撤销与重做、取消另存、固定后的尺寸和单张关闭，不保存或复制图像。

人工复验时，在不同缩放比例的左右屏跨屏框选棋盘格，检查尺寸与接缝。用中文输入法输入两行文字，遮挡模拟账号后比较 PNG、可清空的测试剪贴板及贴图。检查热键冲突、取消保存、剪贴板占用、鼠标穿透与托盘恢复。在其他程序持续输入时移动贴图，验证不抢焦点。覆盖全屏、锁屏、睡眠、拔屏和退出。

### 界面测试与 README 配图

可选的[界面测试](./scripts/test-bilingual-ui.cjs)使用 Node.js、已安装的 Microsoft Edge 和 Playwright Core。测试依赖仅装在 `target` 下。第二条命令检查两种语言、用时、筛选、焦点和窄屏布局。第三条命令会用模拟任务、通知和系统状态覆盖两套共 26 张 PNG，仅在需要更新配图时运行。

```powershell
npm install --prefix .\target\ui-tools --ignore-scripts --no-package-lock --no-save --no-audit --no-fund playwright-core@1.60.0
node .\scripts\test-bilingual-ui.cjs
node .\scripts\test-bilingual-ui.cjs --update-images
```

[产品交互回归](./scripts/test-product-ui.cjs)复用上面的测试依赖，检查双语首次引导、匿名编号、辅助名称、示例详情与返回、状态筛选、保留未读、隐藏和恢复、跳转重试、离线提示、诊断复制与还原。加 `--matrix` 覆盖 8 种宽度、100% 至 400% 的 10 档模拟缩放和 5 个视图（含截图设置）。

```powershell
node .\scripts\test-product-ui.cjs --matrix
```

[通知、系统和截图设置回归](./scripts/test-ui.cjs)复用上面的测试依赖，检查预览偏好、授权等待、空筛选、单条查看、删除确认、迟到回执和系统读数。测试使用本地演示、虚构消息和模拟设备状态，不会启动真实客户端或读取 Windows 通知。截图写入 `target\ui-smoke`。

```powershell
node .\scripts\test-ui.cjs
```

**签名版人工验收**　在干净测试账户安装后，先检查 `--check-identity`。分别验证取消、拒绝和允许。用模拟通知验证新增、合并、移除、撤销授权时清空、重新开启不重播、锁屏休眠恢复和托盘退出。确认升级保留个人设置，卸载后没有残留包身份。未签名构建的实机结果仅适用于本机兼容模式。

## 参与开发

阅读[协作规范](./AGENTS.md)、[客户端架构](./docs/architecture.md)和 [PR 模板](./.github/pull_request_template.md)。日常开发从 `dev` 开分支，向 `dev` 提交 PR。所有提交的改动统一追加到 [CHANGELOG.md](./CHANGELOG.md) 的「未发布」下。发布时从 `dev` 向 `release` 提交 PR，合入后基于确认的 `release` 提交重新构建和测试。

```powershell
git clone --branch dev https://github.com/huaxiaojilzg/Disland.git
Set-Location -LiteralPath .\Disland
git status --short --branch
git switch -c docs/prototype-scope
```

[黑猫交互方案](./docs/design/cat-island/index.html)提供可操作的桌面示例。[Codex 原型](./docs/design/island-concepts/codex/README.md)和[多场景概念稿](./docs/design/island-concepts/README.md)保留早期设计，其中的音乐界面仍为概念展示。

## 许可证

[MIT](./LICENSE)
