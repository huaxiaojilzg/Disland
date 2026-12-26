# Disland

[简体中文](./README.md) · **English**　|　[Download for Windows x64](https://github.com/huaxiaojilzg/Disland/releases/latest) · [Changelog](./CHANGELOG.md)

Disland shows local Codex task status at the top of your Windows desktop. Blue means running, green means unread and an amber ring means pending. Task titles are hidden by default. Expand the strip to see counts, check a result or reveal titles and return to a conversation. Background updates and completion greetings leave your keyboard focus where it is.

![One completed task and two running tasks in the English overview](./docs/design/cat-island/en/overview.png)

[Compact strip](./docs/design/cat-island/en/compact.png) · [All tasks](./docs/design/cat-island/en/more.png) · [Task details](./docs/design/cat-island/en/detail.png) · [Completion greeting](./docs/design/cat-island/en/greeting.png) · [Status animation](./docs/design/cat-island/status-breathing.gif)

The screenshots show titles for sample tasks from the [offline demo](./docs/design/cat-island/demo.html?lang=en). After downloading the source, open `docs/design/cat-island/demo.html` in a browser and append `?lang=en` to the local URL for English sample titles. You can try the pull cord, switch languages and mark results as read without connecting to Codex.

> **Version note**　This guide covers the 0.4.0 candidate. Windows notifications arrived in 0.3.0 and system status in 0.4.0. Both builds await signing and verification. The public v0.2.7 build predates these features, title privacy controls and the language selector. Try the [offline demo](./docs/design/cat-island/index.html?lang=en) with sample data.

## Install and launch

1. Open [GitHub Releases](https://github.com/huaxiaojilzg/Disland/releases/latest). Under **Assets**, download the file ending in `-windows-x64-setup.exe` and the matching `SHA256SUMS.txt`. The v0.2.7 installer is unsigned, so Windows may report an unknown publisher. You can compare the SHA-256 hash with the one in the checksum file.
2. Quit any running copy of Disland from the system tray. Run the installer. It installs for your account in `%LOCALAPPDATA%\Programs\Disland`, creates a Start menu entry and offers a desktop shortcut. No administrator access is needed. If prompted, install the [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/#download) and run setup again.
3. Launch Disland from Start and open Codex under the same Windows account. You don't need an API key or Node.js. The first time you expand the strip, choose **Counts only**, **Show titles** or **Try a sample**. Older profiles without a title preference get the same choice. Results that finished before the first connection start out as read. Find them under **More → All**.

To check the installer in PowerShell, run this in the download folder. Replace the example version with the one you downloaded.

```powershell
Get-FileHash -Algorithm SHA256 .\Disland-0.2.7-windows-x64-setup.exe
```

**Updates and removal**　Quit Disland before running a newer installer or switching from the portable executable. To uninstall, open **Windows Settings → Apps**, select Disland and choose **Uninstall**. Upgrades and uninstallations keep preferences, read markers and WebView2 data. To roll back, uninstall the newer version before installing an earlier one.

## Language, titles and cat settings

Expand the strip and click the gear in the upper right to open **Island settings**. You can also right-click the tray icon or an empty area of the island and choose **Language → English**. In the Chinese interface, select **灵动岛设置 → 界面语言 → English**.

![Island settings with System, Simplified Chinese and English choices and two independent cat switches](./docs/design/cat-island/en/settings.png)

| Setting | Default | What it does |
| --- | --- | --- |
| Language | System | Uses Simplified Chinese for a Chinese Windows display language and English otherwise. Choose **简体中文** or **English** to override it. The interface, times, messages and tray menu update immediately. Conversation titles, filters and read markers stay intact |
| Show task titles | Off | The strip shows status and counts. Lists and details use task numbers. **Reveal titles** applies to the current view only. Leaving the view, losing focus or collapsing hides them again. Right-click the tray icon and choose **Hide task titles now** to switch back to counts |
| Show hanging cat | On | Click the cat to expand or collapse. Pull it down at least 32 logical pixels to expand or push it up the same distance to collapse. A short pull springs back. Esc cancels a drag. The strip works with the cat hidden |
| Greet on completion | On | The cat waves silently for about two seconds when a running task succeeds while the island is collapsed. Nearby completions share a greeting. Full-screen apps, startup, reconnection, failures and interruptions suppress it |
| Display | Primary | On a multi-monitor setup, choose a display from the context menu for the current session. Disland stays at the top of the work area, below a top taskbar, and hides when a full-screen app covers the display |

Disland saves your language and both cat preferences across restarts. The installer language applies only to setup. The **Cat on duty** theme uses a black strip and graphite panels. Windows reduced motion settings keep the running dots and greeting still.

## Everyday use

| Action | Result |
| --- | --- |
| Click the strip, or focus it and press Enter or Space | Expands without marking results as read. With titles on, up to three columns show the latest unread result, running tasks, other unread results and then pending tasks. Each conversation gets at most one column |
| Select a title or **Open in Codex** | Marks an ordinary unread result as read only after Disland confirms the correct conversation opened. An invalid ID, missing client, failed launch or unconfirmed jump preserves the reminder. Try again in details. Later results, new turns and manually kept reminders are unaffected |
| Click the status, time or summary | Opens details and marks an ordinary unread result as read. If the task finishes while you are viewing it, or a jump goes unconfirmed, select the result to acknowledge it. The outcome stays separate from the read marker |
| Choose **Mark as unread** | Keeps the reminder until you choose **Mark as read**. When the conversation starts a new turn, the previous reminder moves to **More** with an **Earlier** prefix |
| Choose **More** | Filter by **All**, **Unread**, **Running** or **Pending**. Read results stay in **All**. Returning from settings or details restores the filter and scroll position |
| Choose **Hide from overview** in pending task details | The task stays in the list. Choose **Show in overview** to undo. New activity or a restart brings the task back |
| Press Esc, click the up arrow or switch windows | Esc goes back one level. The arrow and switching windows collapse the island. F5 refreshes tasks |
| Use the tray icon | Click to expand or collapse. Right-click for settings and **Quit Disland**. Starting another instance with the same data directory expands the existing window |

**Opening conversations**　Disland builds a [local conversation link](https://learn.chatgpt.com/docs/app/commands) from the selected task. It verifies the official Codex app, foreground window and toolbar title. With partial logs, it can still confirm a unique title from a complete index. It only selects a sidebar entry when task data is available and the target can be identified unambiguously. Links target conversations, without selecting a specific past message. If a title is ambiguous or a project is collapsed, check that Codex is installed, expand the project and retry from the details.

## Windows notifications

![Two sample messages in one alert](./docs/design/cat-island/en/alert.png)

1. Click **Alerts** in the overview to open [Notifications](./docs/design/cat-island/en/inbox.png). Open [Notification settings](./docs/design/cat-island/en/preferences.png) there or under **Island settings**.
2. Turn on **Connect to Windows notifications** and respond to Windows. Access is off by default. Windows grants access to all app notifications visible to the listener. Disland applies your app filters locally. Turn access off to stop the listener and clear the in-memory inbox. To revoke system permission, go to **Windows Settings → Privacy & security → Notifications**.
3. The default view shows the app, time and count. **Show titles and messages** may reveal private text or verification codes. **Manage apps** lets you block individual apps or select the only apps to show. The list includes apps seen in the current session.
4. New alerts stay for 2, 4, 6 or 8 seconds. Group messages from the same app or show each separately. Opening an item or marking everything read only changes Disland's count for this session. **Remove from Windows** requires a separate confirmation and affects that one notification.
5. Opening the panel, full-screen apps and Do not disturb suppress banners. If quiet status is unknown, Disland updates silently by default. Startup and resume sync existing items without replaying them. Press F5 to refresh. If access is denied or revoked, reconnect manually.

Disland uses [Windows Notification Listener](https://learn.microsoft.com/en-us/windows/apps/develop/notifications/app-notifications/notification-listener) to sync current Windows app notifications. Custom popups and secure desktop prompts are outside its scope. Windows controls its own banners. Titles, messages, app icons and read status stay in memory. The sparse identity package requires Windows 10 version 2004 or later. If registration fails, Codex features still work, but notification access may be periodic or unavailable. **Periodic sync** means Disland is connected and checks for changes about every two seconds.

## System status

Open [System status](./docs/design/cat-island/en/system.png) under **Island settings**. Each of the seven sources starts off, including after upgrades. Enable the sources you want, or use **Enable all**. They work independently of Windows notification access. The panel shows current readings. Click a banner to reopen the panel.

![Sample volume alert](./docs/design/cat-island/en/volume.png)

| Source | What it shows |
| --- | --- |
| Output volume | Volume and mute for the default output. Repeated changes update one meter. |
| Microphone mute | System mute of the default input. No audio capture. Mute inside a meeting app may differ. |
| Power source | Connection to or removal of external power, with charge status where available. |
| [Low battery](./docs/design/cat-island/en/battery.png) | One alert at or below 20% on battery. Connecting power or reaching 25% re-enables the alert. |
| Network | Default Wi-Fi, Ethernet, cellular, local or offline status. Network names are never read. Changes between networks of the same type can go unnoticed. |
| Bluetooth audio | Connected headphones and speakers reported by the classic Bluetooth API. If enumeration fails, Disland shows the Bluetooth radio state when available. LE-only devices may be unavailable. |
| USB devices | Device arrivals, removals and swaps. A composite device counts once. |

One banner appears at a time. Low battery takes priority, followed by mute and volume, power and connections, notifications, then task greetings. Up to five pending alerts expire after 6.5 seconds. Opening the panel, dragging, full-screen windows, startup and resume suppress stale banners. **Follow Do not disturb** defaults to silent updates if quiet status is unavailable.

These read-only sources never change Windows settings. Only preferences are saved. There is no device or network history. Missing sources show **Unavailable** and recover without replaying old alerts. Turning off all sources releases subscriptions and stops polling. Windows still controls its own banners and volume indicator.

## Data and privacy

Every two seconds, Disland checks local conversations. It reads titles from `session_index.jsonl` and task events from `rollout-*.jsonl` under `sessions`. It skips archives and recognized subagents. It doesn't read credentials, write to Codex or start another Codex service. There are no startup entries, global hotkeys or background services.

| Location | Default path | Override |
| --- | --- | --- |
| Codex data | `%USERPROFILE%\.codex` | Set `CODEX_HOME` to the absolute directory containing `sessions` |
| Disland data | `%LOCALAPPDATA%\Disland` | Set `DISLAND_DATA_DIR` to a separate writable absolute directory outside the Codex data directory |

- `state.json` stores the `show_titles` preference, the `language` choice (`system`, `zh-CN` or `en`), cat preferences, system switches, alert settings, app identifier digests, first connection time and read markers. The adjacent `WebView2` folder contains runtime data. Older profiles default to **System**. Disland tracks read status independently of Codex.
- The island shows status, elapsed time and the latest activity category. When titles are visible, missing names appear as **Untitled task**. It omits prompts, model replies and tool output. Disland saves your choice to show titles on a clean exit. If it cannot save or exits unexpectedly, titles stay hidden. When sharing your screen, hide task titles from the tray and switch off notification previews separately.
- A new turn restarts the timer. Only an explicit completion, failure or interruption ends a task. After **30 minutes without activity** or an unknown outcome, the task moves to **Pending** with its last activity time. Pending tasks never trigger a success greeting. Activity, a delayed outcome or a new turn can update the task. The blue dot pulses every 2.4 seconds regardless of progress and stays still when offline.

### First connection and local recovery

- A connected folder can be empty. Start a task in Codex or try a sample to see how a task finishes. The sample never opens Codex or writes read markers. Exit it yourself or wait for a real task update. If only history is available, the overview reports **Connected. No new results.**
- Open **Island settings → Diagnostics and recovery** to check the session folder, title index, log format and local settings independently. Use **Check again** after fixing a problem. Disland waits for incomplete lines. It skips event lines over 2 MiB and counts them here without raising a warning. Malformed records and unknown outcomes still trigger warnings. Tasks keep updating without a title index. **Preview summary** lets you review the version, platform, status and counts before choosing to copy them.
- **Back up and reset** saves an exact copy of the current settings file in `backups` inside the data folder, then resets read markers and cat preferences. Existing results become read history. If the backup fails, the operation stops. **Restore backup** preserves the current file and uses the most recent valid backup. Both actions require confirmation and hide task titles. Wait for the result before starting another recovery. A pending jump cannot mark a restored task as read. They leave the current language, notification preferences, system switches and Codex data intact. Backups may contain conversation IDs. Keep them private. The app preserves other compatible settings from the current file and pauses automatic writes for unsupported profile versions.

### Troubleshooting

| Symptom | What to check |
| --- | --- |
| No tasks yet | Confirm that Codex has written local sessions. Check your Windows account and `CODEX_HOME`. Look under **More** if all results are read |
| Session folder, title index or log error | Check the last sync time in the overview, `sessions`, `session_index.jsonl` and read permissions. Select **Retry**. Updates resume automatically when the source returns. The log format can change across Codex versions |
| Local changes not saved | Check write permissions, file locks and free space. Disland stops writing if the file is damaged or needs a newer version. Repair it and retry, or back up and reset from local diagnostics |
| No language selector | Check the running version. Quit older instances and start a build with bilingual support. Changing the setup language leaves the app preference intact |

## Build from source

On Windows x64, install the Rust MSVC toolchain version 1.92 or newer, Visual Studio C++ Build Tools and the Windows SDK. A regular build uses WebView2 and the Visual C++ x64 runtime. Installer builds link the Visual C++ runtime statically. Run the following in PowerShell from the repository root.

```powershell
cargo build --release --locked
.\target\release\disland.exe
```

Both languages and the interface are embedded in `target\release\disland.exe`. You can copy the executable on its own. The following read-only check prints connection status and counts without titles, paths or conversation IDs. It leaves the first connection time unset. Exit code `0` means success. Code `1` indicates a directory, scan or configuration problem.

```powershell
.\target\release\disland.exe --check | Out-String
$LASTEXITCODE
```

### Windows installer

Packaging also requires PowerShell 7.4+ and [Inno Setup 7](https://jrsoftware.org/isdl.php) with the Simplified Chinese language file. Version 7.1.1 has been tested. For a custom compiler location, append `-Iscc 'full\path\to\ISCC.exe'` to the build command.

```powershell
pwsh -NoProfile -File .\scripts\build-installer.ps1
pwsh -NoProfile -File .\scripts\test-installer.ps1
```

The [build script](./scripts/build-installer.ps1) invokes [Inno Setup](./scripts/disland.iss). Each mode writes the versioned installer and `SHA256SUMS.txt` to its own directory. Use `Local` (the default, `target\installer`) or `IdentityTest` (`target\identity-test`) only for local tests. IdentityTest uses the Windows SDK to verify the embedded and external manifests and install the assets without adding a certificate or granting notification access.

```powershell
pwsh -NoProfile -File .\scripts\build-installer.ps1 -Mode IdentityTest
pwsh -NoProfile -File .\scripts\test-installer.ps1 -Mode IdentityTest
pwsh -NoProfile -File .\scripts\build-installer.ps1 -Mode Signed -SigningThumbprint $env:DISLAND_SIGNING_THUMBPRINT
pwsh -NoProfile -File .\scripts\test-installer.ps1 -Mode Signed
```

For `Signed`, use a trusted code-signing certificate with its private key in the current user's personal certificate store. Keep keys outside the repository. Use `-Timestamp` to override the timestamp server. The [identity builder](./scripts/build-identity.ps1) generates a [sparse MSIX](https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/guides/sparse). The per-user [registration script](./scripts/identity.ps1) runs in Windows PowerShell. `disland.exe --check-identity` exits with 0 when Disland has package identity and 1 otherwise, without opening the UI or requesting access. Only publish verified signed files from `target\signed\<version>` rebuilt from the approved `release` commit.

Pass `-PreviousInstaller` and an earlier setup path with its matching checksum file to test an upgrade. Add `-WindowSmoke` to exercise the installed executable with the isolated Windows fixtures and capture screenshots before reinstalling. On a signed build, verify identity, consent, refusal, cancellation, revocation, simulated arrivals, merging, removal, sleep and resume, tray exit, and package removal on uninstall in a clean test account.

Run the [installer test](./scripts/test-installer.ps1) under a test account without Disland installed. It temporarily writes to the current user's Start menu and Windows uninstall list. It stops if it finds an existing installation or shortcut. It checks the hash, Chinese setup, English reinstallation, shortcuts, diagnostics, uninstallation and profile retention. For a manual upgrade check, install an earlier version, quit the app, run the new installer and check the version and read markers.

## Verification

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
pwsh -NoProfile -File .\scripts\test-check.ps1
pwsh -NoProfile -File .\scripts\test-windows.ps1 -Capture
```

The [read-only diagnostic tests](./scripts/test-check.ps1) use temporary fixtures for missing folders and indexes, empty history, unknown results, partial writes, invalid settings and redaction.

The [Windows test](./scripts/test-windows.ps1) needs PowerShell 7.4+, an interactive desktop and at least 800 × 540 logical pixels on the primary work area. It uses isolated sample sessions to test first launch, sample isolation, title privacy, pending tasks, backup and recovery, expansion, focus, click-through regions, languages, notification and system settings, filters, new turns, greetings, invalid links, read markers and exit. Keep the test window in the foreground. Omit `-Capture` to skip screenshots in `target\windows-smoke`. Add `-ProductOnly` to run the first connection and recovery flows on their own. `-PostClicks` routes pointer input to the test process on an isolated Win32 desktop and also exercises the tray privacy command.

For a manual check, switch languages, inspect the checked tray item, times and error messages, then restart. Type in another app during a task completion and verify that focus stays there. Enter and leave full-screen mode. Switch between monitors with different scaling and check centering, cat alignment and click-through corners. Confirm refresh after sleep and check that the desktop is clickable after exit. Test real links only with conversations you are authorized to view.

The [read-only hardware check](./src/desktop/system.rs) starts, reconnects and stops the sensors. It reports availability and, when classic Bluetooth enumeration fails, the radio state. The Windows test also briefly enables these sources in its isolated profile. Neither test records audio, changes volume or networks, or requests notification access.

```powershell
cargo test --locked read_only_sensors -- --ignored --nocapture
```

Run `pwsh -NoProfile -File .\scripts\test-windows.ps1 -LiveSignals` separately on an interactive desktop with notification access already granted. It checks seven system readings in an isolated profile, temporarily registers a test sender for the current user and sends a silent Windows toast. Only that sender is allowed and previews stay off. It checks the badge, read state and removal, then cleans up the test toast and registration. Optional `-Capture` screenshots include device status.

On a test device, verify volume changes, speaker and microphone mute, power, low battery, network changes, Bluetooth audio and USB connections. Confirm that switching off a source stops its alerts and resuming never replays prior events.

### UI checks and README screenshots

The optional [UI test](./scripts/test-bilingual-ui.cjs) requires Node.js and Microsoft Edge. The first command installs Playwright Core under `target`. The second command tests both languages, durations, filters, focus and narrow layouts. Run the last command only when you want to replace all 24 README screenshots with fresh renders of the samples.

```powershell
npm install --prefix .\target\ui-tools --ignore-scripts --no-package-lock --no-save --no-audit --no-fund playwright-core@1.60.0
node .\scripts\test-bilingual-ui.cjs
node .\scripts\test-bilingual-ui.cjs --update-images
```

The [product tests](./scripts/test-product-ui.cjs) use the same dependencies. Run `node .\scripts\test-product-ui.cjs --matrix` to test both languages, the first-run choice, private accessible names, samples, pending results, failed links, previewed clipboard data and recovery. The layout matrix covers four main views at eight widths and ten simulated scale factors from 100% to 400%.

The [notification and system tests](./scripts/test-ui.cjs) use the same dependencies with fictional notifications and simulated device readings. Run `node .\scripts\test-ui.cjs` to check both languages, privacy controls, filtering, deletion and resizing without reading the Windows inbox.

## Contributing

Read the [collaboration guide](./AGENTS.md), [architecture](./docs/architecture.md) and [PR template](./.github/pull_request_template.md). Branch from `dev` and open pull requests against `dev`. Record changes under `未发布` in [CHANGELOG.md](./CHANGELOG.md). Releases go through a pull request from `dev` to `release`. Rebuild and test the confirmed `release` commit.

```powershell
git clone --branch dev https://github.com/huaxiaojilzg/Disland.git
Set-Location -LiteralPath .\Disland
git status --short --branch
git switch -c docs/prototype-scope
```

The [interactive design guide](./docs/design/cat-island/index.html) includes additional demo controls. The [Codex prototype](./docs/design/island-concepts/codex/README.md) and [early concepts](./docs/design/island-concepts/README.md) are design references. Music is still a design concept.

## License

[MIT](./LICENSE)
