# AGENTS.md

## 项目

NAGATO（`nagato`）：polyrepo 工作区的仓库地图生成器。Rust 单二进制，依赖只有 clap、serde、serde_json、toml、anyhow。只读 git 元数据和清单文件，不读源码、不联网、不往工作区写东西。

## 不变量

改代码前先确认这些还成立：

1. `INDEX.md`、`catalog.json` 是纯产物，随时可以删了重建；人只改 `nagato.toml`。
2. 说明只有两种来源：overlay 里手写的 `desc`，或从 `package.json` / README 抽的草稿，草稿用 `Row.draft` 标记，由渲染层加前缀，`desc` 本身保持干净。
3. 路径即身份。条目路径是 overlay 的 key：不带 name 的根下就是相对路径，带 name 的根下以 `name/` 开头；`Scanned.rel` 永远是相对所在根的路径。目录消失的条目进 `missing`，overlay 里的说明不动。
4. worktree 是一等公民：`Kind::Worktree` 且 `main` 已解析的挂到主检出行，不单独成行；主检出在工作区外的才独立。
5. 唯一写出的位置是 home 目录（`--home` / `$NAGATO_HOME` / `<root>/.nagato`）和 `[workspace] index` 指定的文件。
6. 退出码：0 正常，1 `resolve` 没命中，2 出错。`check` 在没有待补和失效时必须无输出、退出 0。
7. `nagato.toml` 向后兼容：新增字段必须是 `Option` 或带 `serde(default)`，老文件照常能读。

## 命令

```sh
cargo build
cargo test                                  # 单元测试 + tests/cli.rs（真实 git 仓库与 worktree）
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo build --release && ./target/release/nagato --root <某个多仓库目录> --home /tmp/nagato update   # 真实工作区验证
```

提交前四条都要过；CI（`.github/workflows/ci.yml`）在 push 和 PR 上跑同样四条，另加 1.85 的 `cargo check` 守住 `rust-version`。

## 结构

| 文件 | 职责 |
| --- | --- |
| `src/main.rs` | 入口：解析参数、把错误映射到退出码 |
| `src/cli.rs` | clap 定义、根目录与 home 解析（`--root` 可重复 / `$NAGATO_ROOT` / overlay 的 `roots`、`root`；只有 overlay 里的根能带 name）、子命令分发与输出 |
| `src/app.rs` | `init` / `update` 写文件策略、overlay → scan → model 的编排、日期 |
| `src/scan.rs` | 按根遍历（先查 `.git` 再剪枝，所以叫 `build` 的仓库也能被发现）、并行取 git 元数据、清单识别、worktree 归并、多根重名检查 |
| `src/git.rs` | 只读 git 调用；`normalize_remote` 把远端 URL 规范成 `host/group/repo` |
| `src/overlay.rs` | `nagato.toml` 的数据结构与骨架生成；文件名 `FILE`，overlay 里路径的 `~/` 展开 |
| `src/model.rs` | scan ⊕ overlay → `Report`（sections / unassigned / todo / missing） |
| `src/render.rs` | markdown、catalog.json、`check` 与 `todo` 的输出 |
| `src/resolve.rs` | 短语匹配与分值：别名 > 目录名 > 说明 > 路径 > 备注 |

## 约定

- 注释只写类型表达不出来的契约和设计理由；代码即注释。
- 提交信息：中文，Angular 约定式提交前缀（`feat:` / `fix:` / `docs:` / `chore:`）。
- 文档、帮助文案、注释都用中文；命令名与字段名用英文。
- 不引入需要运行时网络或 LLM 的依赖；新增依赖前先问。
- 测试用 `tempfile` 建真实仓库，不要 mock git。
