# Disland

Disland 是一个面向 Windows 的桌面灵动岛项目。我们希望把简短的状态和通知放在屏幕上方的小浮层里，让你在打字时也能看见提示，需要时再展开查看详情。

> **项目刚刚起步。** 当前仓库只有项目文档和协作规范，暂无可运行的客户端、安装包或构建命令。首个目标平台是 Windows，最低系统版本和技术栈尚未确定。

## 首个原型设想

建议先用一条模拟事件验证交互。下面是讨论起点，具体功能范围待确认。

| 场景 | 期望体验 |
| --- | --- |
| 正在其他窗口打字 | 灵动岛保持收起，不抢走键盘焦点 |
| 收到模拟事件 | 岛内显示简短提示，当前输入继续 |
| 主动查看 | 点击灵动岛展开详情，再次点击收起 |
| 退出客户端 | 进程退出，浮层消失，原位置可以正常点击 |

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
| [AGENTS.md](./AGENTS.md) | 分工、Git 提交、验证和合并规范 |
| [CHANGELOG.md](./CHANGELOG.md) | 追加提交记录，查阅历史改动和发布版本 |
| [PR 模板](./.github/pull_request_template.md) | 提交评审前逐项检查 |

## 许可证

本项目采用 [MIT 许可证](./LICENSE)。
