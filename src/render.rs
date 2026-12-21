use crate::model::{Report, Row};
use anyhow::Result;
use serde::Serialize;
use std::path::Path;

pub fn markdown(r: &Report, overlay: &Path) -> String {
    let mut out = format!(
        "# {} — 仓库地图\n\n> 由 `nagato update` 生成，不要手改；说明写在 `{}`。快照 {}，{} 个仓库、{} 个 worktree。\n\n",
        r.title,
        overlay.display(),
        r.snapshot,
        r.repo_count,
        r.worktree_count
    );
    if let Some(p) = &r.preamble {
        out.push_str(p.trim_end());
        out.push_str("\n\n");
    }
    for s in &r.sections {
        table(&mut out, &s.title, &s.rows);
    }
    table(&mut out, "未归类", &r.unassigned);
    table(&mut out, "待补 ⚠️", &r.todo);
    table(&mut out, "已失效", &r.missing);
    out
}

fn table(out: &mut String, title: &str, rows: &[Row]) {
    if rows.is_empty() {
        return;
    }
    out.push_str(&format!(
        "## {title}\n\n| 路径 | 说明 | 最近提交 | 备注 |\n| --- | --- | --- | --- |\n"
    ));
    for row in rows {
        let desc = if row.draft {
            format!("⚠️ draft: {}", row.desc)
        } else {
            row.desc.clone()
        };
        out.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            cell(&row.path),
            cell(&desc),
            row.head,
            cell(&notes(row))
        ));
    }
    out.push('\n');
}

fn notes(row: &Row) -> String {
    let mut parts = row.notes.clone();
    if !row.worktrees.is_empty() {
        let list: Vec<String> = row
            .worktrees
            .iter()
            .map(|w| match &w.branch {
                Some(b) => format!("`{}`（{b}）", w.path),
                None => format!("`{}`", w.path),
            })
            .collect();
        parts.push(format!("worktree: {}", list.join("、")));
    }
    parts.join("；")
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

#[derive(Serialize)]
struct Catalog<'a> {
    tool: &'a str,
    snapshot: &'a str,
    roots: &'a [String],
    repos: Vec<&'a Row>,
}

pub fn catalog_json(r: &Report) -> Result<String> {
    let catalog = Catalog {
        tool: "nagato",
        snapshot: &r.snapshot,
        roots: &r.roots,
        repos: r.all_rows().collect(),
    };
    Ok(serde_json::to_string_pretty(&catalog)?)
}

/// 给调度器 pre-check 用：有待补或已失效才有输出。
pub fn check_report(r: &Report) -> String {
    let total = r.todo.len() + r.missing.len();
    if total == 0 {
        return String::new();
    }
    let mut out = format!("nagato：{total} 项待处理（`nagato todo` 查看）\n");
    list(&mut out, "待补", &r.todo);
    list(&mut out, "已失效", &r.missing);
    out
}

fn list(out: &mut String, title: &str, rows: &[Row]) {
    if rows.is_empty() {
        return;
    }
    out.push_str(&format!("## {title}\n"));
    for row in rows {
        out.push_str(&format!("- `{}` {}\n", row.path, row.desc));
    }
}

pub fn todo(r: &Report) -> String {
    if r.todo.is_empty() {
        return "没有待补。\n".to_string();
    }
    let default_section = r.sections.first().map(|s| s.id.as_str()).unwrap_or("main");
    let mut out = format!(
        "待补 {} 个。把下面的片段粘进 nagato.toml，改好 section / desc 后运行 `nagato update`：\n\n",
        r.todo.len()
    );
    for row in &r.todo {
        out.push_str(&format!(
            "[\"{}\"]\nsection = \"{default_section}\"\n",
            row.path.replace('"', "\\\"")
        ));
        if !row.desc.is_empty() {
            out.push_str(&format!("desc = \"{}\"\n", toml_escape(&row.desc)));
        }
        if !row.notes.is_empty() {
            out.push_str(&format!(
                "note = \"{}\"\n",
                toml_escape(&row.notes.join("；"))
            ));
        }
        out.push('\n');
    }
    out
}

fn toml_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
