use crate::overlay::{Entry, Overlay};
use crate::scan::{Kind, Root, Scanned};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// 条目路径 → 磁盘路径。带前缀的根先匹配，剩下的一律算到没有前缀的那个根上。
fn fs_path(roots: &[Root], entry: &str) -> Option<std::path::PathBuf> {
    for root in roots.iter().filter(|r| r.prefix.is_some()) {
        let prefix = format!("{}/", root.prefix.as_deref().unwrap_or_default());
        if let Some(rest) = entry.strip_prefix(&prefix) {
            return Some(root.path.join(rest));
        }
    }
    roots
        .iter()
        .find(|r| r.prefix.is_none())
        .map(|r| r.path.join(entry))
}

#[derive(Debug, Clone, Serialize)]
pub struct Worktree {
    pub path: String,
    pub branch: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub path: String,
    pub kind: &'static str,
    pub desc: String,
    pub draft: bool,
    pub section: Option<String>,
    pub head: String,
    pub branch: Option<String>,
    pub remote: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Vec<String>,
    pub worktrees: Vec<Worktree>,
    pub missing: bool,
}

#[derive(Debug, Serialize)]
pub struct SectionRows {
    pub id: String,
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub title: String,
    pub roots: Vec<String>,
    pub snapshot: String,
    pub repo_count: usize,
    pub worktree_count: usize,
    pub preamble: Option<String>,
    pub sections: Vec<SectionRows>,
    pub unassigned: Vec<Row>,
    pub todo: Vec<Row>,
    pub missing: Vec<Row>,
}

impl Report {
    pub fn all_rows(&self) -> impl Iterator<Item = &Row> {
        self.sections
            .iter()
            .flat_map(|s| s.rows.iter())
            .chain(self.unassigned.iter())
            .chain(self.todo.iter())
    }
}

pub fn build(roots: &[Root], overlay: &Overlay, scanned: &[Scanned], snapshot: String) -> Report {
    let by_path: HashMap<&str, &Scanned> = scanned.iter().map(|s| (s.path.as_str(), s)).collect();
    let hidden_hosts: Vec<String> = overlay
        .workspace
        .hide_remote_hosts
        .iter()
        .map(|h| format!("{h}/"))
        .collect();
    let worktrees_of: HashMap<&str, Vec<Worktree>> = scanned
        .iter()
        .filter(|s| s.kind == Kind::Worktree && s.main.is_some())
        .fold(HashMap::new(), |mut m, s| {
            m.entry(s.main.as_deref().unwrap_or_default())
                .or_default()
                .push(Worktree {
                    path: s.path.clone(),
                    branch: s.branch.clone(),
                });
            m
        });
    let section_ids: HashSet<&str> = overlay.sections.iter().map(|s| s.id.as_str()).collect();

    let mut rows: Vec<Row> = overlay
        .entries
        .iter()
        .map(|(path, value)| {
            let entry: Entry = value.clone().try_into().unwrap_or_else(|_| {
                eprintln!("nagato: nagato.toml 里 {path} 的字段不合法，按空条目处理");
                Entry::default()
            });
            match by_path.get(path.as_str()) {
                Some(s) => row_from_scanned(s, &entry, &worktrees_of, &hidden_hosts),
                None if fs_path(roots, path).is_some_and(|p| p.exists()) => dir_row(path, &entry),
                None => missing_row(path, &entry),
            }
        })
        .collect();

    let described: HashSet<String> = rows.iter().map(|r| r.path.clone()).collect();
    for s in scanned
        .iter()
        .filter(|s| s.kind == Kind::Repo || s.main.is_none())
    {
        if !described.contains(&s.path) {
            rows.push(row_from_scanned(
                s,
                &Entry::default(),
                &worktrees_of,
                &hidden_hosts,
            ));
        }
    }

    let mut by_section: HashMap<String, Vec<Row>> = HashMap::new();
    let mut unassigned = Vec::new();
    let mut todo = Vec::new();
    let mut missing = Vec::new();
    for row in rows {
        if row.missing {
            missing.push(row);
        } else if row.draft {
            todo.push(row);
        } else {
            match row.section.clone() {
                Some(id) if section_ids.contains(id.as_str()) => {
                    by_section.entry(id).or_default().push(row)
                }
                _ => unassigned.push(row),
            }
        }
    }

    let sections = overlay
        .sections
        .iter()
        .map(|s| SectionRows {
            id: s.id.clone(),
            title: s.title.clone(),
            rows: by_section.remove(&s.id).unwrap_or_default(),
        })
        .collect();

    Report {
        title: overlay.workspace.title.clone().unwrap_or_else(|| {
            roots
                .first()
                .and_then(|r| r.path.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "workspace".to_string())
        }),
        roots: roots.iter().map(|r| r.path.display().to_string()).collect(),
        snapshot,
        repo_count: scanned.iter().filter(|s| s.kind == Kind::Repo).count(),
        worktree_count: scanned.iter().filter(|s| s.kind == Kind::Worktree).count(),
        preamble: overlay.workspace.preamble.clone(),
        sections,
        unassigned,
        todo,
        missing,
    }
}

fn row_from_scanned(
    s: &Scanned,
    e: &Entry,
    worktrees_of: &HashMap<&str, Vec<Worktree>>,
    hidden_hosts: &[String],
) -> Row {
    let desc = e.desc.clone().unwrap_or_default();
    let draft = desc.trim().is_empty();
    let desc = if draft { draft_desc(s) } else { desc };
    let mut notes = Vec::new();
    if !s.stack.is_empty() {
        notes.push(s.stack.join(" / "));
    }
    if let Some(v) = &s.variant {
        notes.push(format!("变体 {v}"));
    }
    if let Some(r) = &s.remote {
        if !r.ends_with(&format!("/{}", s.rel)) {
            let shown = hidden_hosts
                .iter()
                .find_map(|h| r.strip_prefix(h))
                .unwrap_or(r);
            notes.push(format!("远端 {shown}"));
        }
    }
    if let Some(p) = &s.pkg {
        if Some(p.as_str()) != s.rel.rsplit('/').next() {
            notes.push(format!("包名 {p}"));
        }
    }
    if s.kind == Kind::Worktree {
        match &s.main_abs {
            Some(m) => notes.push(format!("worktree，主检出在工作区外：{}", m.display())),
            None => notes.push("worktree".to_string()),
        }
    }
    if s.branch.is_none() {
        notes.push("detached".to_string());
    }
    if s.dirty == Some(true) {
        notes.push("有未提交改动".to_string());
    }
    if s.agents_md {
        notes.push("有 AGENTS.md".to_string());
    }
    if let Some(n) = e.note.as_deref().filter(|n| !n.trim().is_empty()) {
        notes.push(n.to_string());
    }
    Row {
        desc,
        draft,
        path: s.path.clone(),
        kind: match s.kind {
            Kind::Repo => "repo",
            Kind::Worktree => "worktree",
        },
        section: e.section.clone(),
        head: s.head.clone().unwrap_or_else(|| "—".to_string()),
        branch: s.branch.clone(),
        remote: s.remote.clone(),
        aliases: e.aliases.clone(),
        notes,
        worktrees: worktrees_of
            .get(s.path.as_str())
            .cloned()
            .unwrap_or_default(),
        missing: false,
    }
}

fn draft_desc(s: &Scanned) -> String {
    let from_pkg = s
        .pkg_desc
        .as_deref()
        .map(|d| d.trim_start_matches(['>', ' ']).trim())
        .filter(|d| !d.is_empty());
    from_pkg
        .or(s.readme_head.as_deref())
        .unwrap_or("（无草稿）")
        .to_string()
}

fn dir_row(path: &str, e: &Entry) -> Row {
    let desc = e.desc.clone().unwrap_or_default();
    Row {
        path: path.to_string(),
        kind: "dir",
        desc: desc.clone(),
        draft: desc.trim().is_empty(),
        section: e.section.clone(),
        head: "—".to_string(),
        branch: None,
        remote: None,
        aliases: e.aliases.clone(),
        notes: vec!["非 git".to_string()],
        worktrees: Vec::new(),
        missing: false,
    }
}

fn missing_row(path: &str, e: &Entry) -> Row {
    Row {
        path: path.to_string(),
        kind: "missing",
        desc: e.desc.clone().unwrap_or_default(),
        draft: false,
        section: None,
        head: "—".to_string(),
        branch: None,
        remote: None,
        aliases: e.aliases.clone(),
        notes: vec!["目录已不存在".to_string()],
        worktrees: Vec::new(),
        missing: true,
    }
}
