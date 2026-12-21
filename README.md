# NAGATO

[![CI](https://github.com/bangbang93/nagato/actions/workflows/ci.yml/badge.svg)](https://github.com/bangbang93/nagato/actions/workflows/ci.yml)

**N**agato **A**lways **G**ets **A**ll **T**rees **O**rganized

长门有希是「情报统合思念体」的人形界面，负责把一切信息系统化。NAGATO 是你工作区的那个界面：一个文件夹里几十到几百个 git 仓库，人和 coding agent 都能在不到一秒内回答「X 在哪、是什么、哪个是变体或 worktree、还活着吗」，而且这份地图不需要人定时维护。

## 为什么

一个 polyrepo 工作区长这样：

```
~/code/
├── platform/
│   ├── billing/            主检出
│   ├── billing-fix-42/     同一仓库的 worktree
│   └── billing-ee/         企业版变体，独立仓库
├── forks/acme/             按客户分叉的变体
└── docs/                   不是 git 的资料目录
```

手写索引一周就过期：新 clone 的仓库不在里面，worktree 来了又走，最近提交日期全错。现有工具各缺一半：

- 多仓库状态面板（gita、mani、gitstare）知道哪个仓库脏了、落后了，不知道它是什么；产物是 TUI / JSON，agent 读不了。
- 单仓库文档生成器（repowise、dox）面向文件，一个仓库一份。
- 从代码推仓库关系的地图（cairn）要读遍每个文件，没有 worktree、变体目录、非 git 目录的约定。

NAGATO 只做一件事：**索引是纯产物，人只维护一层说明。**

```
scan（磁盘事实）  +  nagato.toml（人写的说明）  →  INDEX.md + catalog.json  +  待补队列
```

- 不读源码、不联网、不往工作区写东西（home 可以放在工作区外）。
- 扫描只碰 git 元数据和几个清单文件，170 个仓库的工作区约 0.06 秒。
- 新仓库自动出现在「待补」并带一行草稿；目录消失进「已失效」，说明不丢。
- worktree 挂在主检出那一行，不是散落的目录。

## 安装

需要 Rust 1.85+ 和 git。

```sh
cargo install --git https://github.com/bangbang93/nagato
```

## 快速开始

```sh
cd ~/code              # 直接包含各仓库的文件夹，本身不能是 git 仓库
nagato init            # 扫一次，生成 nagato.toml 骨架和 .nagato/INDEX.md
nagato todo            # 看待补队列，附上可粘进 nagato.toml 的片段
$EDITOR .nagato/nagato.toml
nagato update          # 重新生成；内容没变不写文件
```

`nagato.toml` 一仓库一段，key 是相对工作区根目录的路径：

```toml
[workspace]
title = "code"
# preamble = """给 agent 的规则，原样出现在 INDEX.md 开头"""
# variant_dirs = ["forks"]
# variant_suffixes = ["-ee"]
# hide_remote_hosts = ["gitlab.example.com"]

[[section]]
id = "platform"
title = "platform — 平台服务"

["platform/billing"]
section = "platform"
desc = "计费服务：订阅、发票、对账"
aliases = ["billing", "计费"]
note = "改数据库迁移前先看 platform/billing/docs/MIGRATION.md"
```

`INDEX.md` 按 section 分表，固定四列：路径、说明、最近提交、备注。备注自动拼上技术栈、变体、远端与本地路径不一致之处、包名、worktree 列表（含分支）、是否有 AGENTS.md。没写 `section` 的进「未归类」；没写 `desc` 的进「待补」；路径不存在的进「已失效」。

## 命令

| 命令 | 做什么 |
| --- | --- |
| `nagato init` | 扫描，生成 `nagato.toml` 骨架（已存在则保留）与索引 |
| `nagato update` | 重新扫描并重写 `INDEX.md` / `catalog.json`，内容没变不写 |
| `nagato check` | 给调度器用：有待补或已失效就打印清单，否则无输出 |
| `nagato resolve <短语>` | 在路径、说明、别名、备注里找，输出路径；没命中退出码 1 |
| `nagato todo` | 待补队列 + 可直接粘贴的 TOML 片段 |

全局参数 `--root`（工作区根目录，默认当前目录，可重复）和 `--home`（放 `nagato.toml`、`INDEX.md`、`catalog.json` 的目录，默认 `<root>/.nagato`），也可用环境变量 `NAGATO_ROOT`、`NAGATO_HOME`。

`hide_remote_hosts` 列出的 host 在「远端」备注里省略前缀，适合所有仓库都在同一个自建 GitLab 的情况。

退出码：0 正常，1 `resolve` 没命中，2 出错。

## 给 agent 用

- `INDEX.md` 是普通 markdown。按需加载的机制都行：OpenCode 的 `references`、Claude Code 的 `@` 引入、Codex 的 AGENTS.md 指针。170 个仓库、每个都带说明时约 25 KB，别放进每次都加载的 instructions。
- AGENTS.md 里只需要一条规则：「定位工作区里的仓库先读 INDEX.md；看到 ⚠️ 行且与当前任务相关，补 `nagato.toml` 一行再 `nagato update`。」
- 不想让定时任务白跑 LLM，就只让它在有待补时跑：`nagato check` 无输出就跳过。

## 放在工作区外，以及多个根

home 和工作区可以分开，索引写到任意位置；一个 home 也可以管多个根：

```toml
[workspace]
roots = [
  { path = "~/code" },                 # 不加前缀
  { path = "~/oss", name = "oss" },    # 这个根下的条目路径以 oss/ 开头
]
index = "~/Notes/repos.md"
```

```sh
nagato --home ~/.config/nagato update
```

- `roots` 里的根只在用 `--home` / `$NAGATO_HOME` 指定 home 时生效；`root = "..."` 是单根的简写，两者不能同时出现。
- `--root` 可以重复，`$NAGATO_ROOT` 按路径分隔符拆分；命令行给的根都不带 name，多个根时必须同时指定 `--home`。
- 两个根下出现同名相对路径时必须至少给一方加 `name`，否则 `nagato` 直接报错，不会猜。

## 不做什么

不推仓库间的代码关系（cairn 的领域），不跨仓库跑命令（mani 的领域），不做状态面板（gita 的领域），不索引文件内容（codegraph / repowise 的领域）。

## 许可证

MIT
