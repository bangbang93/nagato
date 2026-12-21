use serde::Deserialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
pub struct ScanOptions {
    pub dirty: bool,
    pub variant_dirs: Vec<String>,
    pub variant_suffixes: Vec<String>,
}

/// 一个工作区根；带 `prefix` 的根下所有条目路径以它开头，多个根之间靠它区分。
#[derive(Debug, Clone)]
pub struct Root {
    pub path: PathBuf,
    pub prefix: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Repo,
    Worktree,
}

#[derive(Debug, Clone)]
pub struct Scanned {
    /// overlay 里的 key，多根时带前缀
    pub path: String,
    /// 相对所在根目录，`/` 分隔
    pub rel: String,
    pub abs: PathBuf,
    pub kind: Kind,
    /// worktree 的主检出（在工作区内时为带前缀的路径）
    pub main: Option<String>,
    pub main_abs: Option<PathBuf>,
    pub remote: Option<String>,
    pub branch: Option<String>,
    pub head: Option<String>,
    pub dirty: Option<bool>,
    pub stack: Vec<&'static str>,
    pub pkg: Option<String>,
    pub pkg_desc: Option<String>,
    pub readme_head: Option<String>,
    pub agents_md: bool,
    pub variant: Option<String>,
}

/// 只在没有 `.git` 的目录上跳过，所以叫 build / dist 的仓库仍能被发现。
const PRUNE: &[&str] = &[
    "node_modules",
    "build",
    "target",
    "dist",
    ".gradle",
    ".kotlin",
    ".idea",
    ".venv",
    "venv",
    "__pycache__",
    "coverage",
    ".nuxt",
    ".output",
    ".next",
    "kotlin-js-store",
];

const STACKS: &[(&str, &str)] = &[
    ("package.json", "Node"),
    ("build.gradle.kts", "Gradle"),
    ("build.gradle", "Gradle"),
    ("settings.gradle.kts", "Gradle"),
    ("pom.xml", "Maven"),
    ("go.mod", "Go"),
    ("Cargo.toml", "Rust"),
    ("pyproject.toml", "Python"),
    ("requirements.txt", "Python"),
    ("Chart.yaml", "Helm"),
    ("docker-compose.yml", "Compose"),
    ("docker-compose.yaml", "Compose"),
    ("pubspec.yaml", "Dart"),
    ("mix.exs", "Elixir"),
];

const READMES: &[&str] = &[
    "README.md",
    "readme.md",
    "README",
    "README.rst",
    "Readme.md",
];

struct Found {
    rel: String,
    abs: PathBuf,
    worktree: bool,
}

pub fn scan(roots: &[Root], opt: &ScanOptions) -> anyhow::Result<Vec<Scanned>> {
    let mut all = Vec::new();
    for root in roots {
        all.extend(scan_root(root, opt)?);
    }
    let mut seen = HashSet::new();
    for item in &all {
        if !seen.insert(item.path.clone()) {
            anyhow::bail!(
                "多个根下都有 `{}`，路径重名；在 overlay 的 roots 里给其中一方加 name 以区分",
                item.path
            );
        }
    }
    all.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(all)
}

fn scan_root(root: &Root, opt: &ScanOptions) -> anyhow::Result<Vec<Scanned>> {
    if root.path.join(".git").exists() {
        anyhow::bail!(
            "{} 本身是 git 仓库；请在直接包含各仓库的父目录运行",
            root.path.display()
        );
    }
    let mut found = Vec::new();
    walk(&root.path, "", &mut found);

    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 16);
    let mut chunks: Vec<Vec<Found>> = (0..threads).map(|_| Vec::new()).collect();
    for (i, f) in found.into_iter().enumerate() {
        chunks[i % threads].push(f);
    }
    let mut items: Vec<Scanned> = std::thread::scope(|s| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                s.spawn(|| {
                    chunk
                        .into_iter()
                        .map(|f| inspect(opt, f, root.prefix.as_deref()))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("扫描线程 panic"))
            .collect()
    });
    attach_worktrees(&mut items);
    Ok(items)
}

fn walk(dir: &Path, rel: &str, out: &mut Vec<Found>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    dirs.sort();
    for (name, path) in dirs {
        let child_rel = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        match git_marker(&path) {
            Some(Marker::Worktree) => out.push(Found {
                rel: child_rel,
                abs: path,
                worktree: true,
            }),
            Some(Marker::Repo) => out.push(Found {
                rel: child_rel,
                abs: path,
                worktree: false,
            }),
            None if PRUNE.contains(&name.as_str()) => {}
            None => walk(&path, &child_rel, out),
        }
    }
}

enum Marker {
    Repo,
    /// `.git` 是文件而不是目录
    Worktree,
}

fn git_marker(dir: &Path) -> Option<Marker> {
    let git = dir.join(".git");
    if git.is_file() {
        Some(Marker::Worktree)
    } else if git.is_dir() {
        Some(Marker::Repo)
    } else {
        None
    }
}

fn inspect(opt: &ScanOptions, f: Found, prefix: Option<&str>) -> Scanned {
    let Found { rel, abs, worktree } = f;
    let kind = if worktree { Kind::Worktree } else { Kind::Repo };
    let main_abs = worktree
        .then(|| {
            crate::git::git(
                &abs,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .and_then(|c| Path::new(&c).parent().map(Path::to_path_buf))
        })
        .flatten();
    let remote = crate::git::git(&abs, &["remote", "get-url", "origin"])
        .and_then(|u| crate::git::normalize_remote(&u));
    let branch = crate::git::git(&abs, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let head = crate::git::git(&abs, &["log", "-1", "--format=%cs"]);
    let dirty = opt
        .dirty
        .then(|| crate::git::git(&abs, &["status", "--porcelain"]))
        .flatten();
    Scanned {
        path: prefix.map_or(rel.clone(), |p| format!("{p}/{rel}")),
        variant: detect_variant(&rel, &opt.variant_dirs, &opt.variant_suffixes),
        stack: detect_stack(&abs),
        pkg_desc: read_package(&abs).1,
        pkg: read_package(&abs).0,
        readme_head: readme_head(&abs),
        agents_md: ["AGENTS.md", "CLAUDE.md"]
            .iter()
            .any(|n| abs.join(n).is_file()),
        rel,
        abs,
        kind,
        main: None,
        main_abs,
        remote,
        branch,
        head,
        dirty: dirty.map(|_| true),
    }
}

/// worktree 挂到主检出上；主检出在工作区外的保持独立。
fn attach_worktrees(items: &mut [Scanned]) {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let mains: std::collections::HashMap<PathBuf, String> = items
        .iter()
        .filter(|i| i.kind == Kind::Repo)
        .map(|i| (canon(&i.abs), i.path.clone()))
        .collect();
    for it in items.iter_mut().filter(|i| i.kind == Kind::Worktree) {
        it.main = it
            .main_abs
            .as_deref()
            .and_then(|m| mains.get(&canon(m)).cloned());
    }
}

fn detect_stack(dir: &Path) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (file, label) in STACKS {
        if dir.join(file).is_file() && !out.contains(label) {
            out.push(label);
        }
    }
    out
}

fn read_package(dir: &Path) -> (Option<String>, Option<String>) {
    #[derive(Deserialize)]
    struct PackageJson {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        description: Option<String>,
    }
    let Ok(text) = std::fs::read_to_string(dir.join("package.json")) else {
        return (None, None);
    };
    let Ok(pkg) = serde_json::from_str::<PackageJson>(&text) else {
        return (None, None);
    };
    let name = pkg.name.filter(|s| !s.is_empty());
    let description = pkg
        .description
        .filter(|d| !d.trim().is_empty() && Some(d.trim()) != name.as_deref().map(str::trim));
    (name, description)
}

fn readme_head(dir: &Path) -> Option<String> {
    let name = READMES.iter().find(|n| dir.join(n).is_file())?;
    let text = std::fs::read_to_string(dir.join(name)).ok()?;
    let line = text.lines().map(str::trim).find(|l| is_prose(l))?;
    let line = strip_links(&strip_html(line.trim_start_matches(['#', '>']).trim()));
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if BOILERPLATE.contains(&line.to_lowercase().as_str()) {
        return None;
    }
    let cut: String = line.chars().take(80).collect();
    (!cut.is_empty()).then_some(cut)
}

fn is_prose(line: &str) -> bool {
    !line.is_empty()
        && !line.starts_with(['!', '<', '[', '|', '`', '-', '*', '='])
        && !line.contains("<img")
        && !line.contains("](http")
}

fn strip_html(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn strip_links(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((start, open, end)) = rest.find("](").and_then(|open| {
        let start = rest[..open].rfind('[')?;
        let end = rest[open + 2..].find(')')?;
        Some((start, open, end))
    }) {
        out.push_str(&rest[..start]);
        let text = rest[start + 1..open].trim_start_matches('!');
        if !text.is_empty() {
            out.push_str(text);
        }
        rest = &rest[open + 2 + end + 1..];
    }
    out.push_str(rest);
    out
}

/// 模板自带的标题，对「这仓库是什么」没有信息量。
const BOILERPLATE: &[&str] = &[
    "readme",
    "docker image",
    "getting started",
    "getting started with create react app",
    "nuxt 3 minimal starter",
    "introduction",
    "installation",
    "usage",
];

fn detect_variant(rel: &str, dirs: &[String], suffixes: &[String]) -> Option<String> {
    let comps: Vec<&str> = rel.split('/').collect();
    for d in dirs {
        if comps.iter().any(|c| *c == d) {
            return Some(d.clone());
        }
    }
    let last = comps[comps.len() - 1];
    suffixes
        .iter()
        .find(|s| last.ends_with(s.as_str()))
        .map(|s| s.trim_start_matches('-').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_variants_from_dirs_and_suffixes() {
        let dirs = vec!["forks".to_string()];
        let suf = vec!["-ee".to_string()];
        assert_eq!(
            detect_variant("platform/forks/acme", &dirs, &suf).as_deref(),
            Some("forks")
        );
        assert_eq!(
            detect_variant("platform/billing-ee", &dirs, &suf).as_deref(),
            Some("ee")
        );
        assert_eq!(detect_variant("platform/billing", &dirs, &suf), None);
    }

    #[test]
    fn readme_head_skips_badges() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("README.md"),
            "[![CI](https://x/badge.svg)](https://x)\n\n<!-- hi -->\n\n# Hello\n",
        )
        .unwrap();
        assert_eq!(readme_head(dir.path()).as_deref(), Some("Hello"));
    }

    #[test]
    fn prefixed_root_is_part_of_the_path_but_not_of_rel() {
        let ws = tempfile::tempdir().unwrap();
        let root = ws.path().join("code");
        std::fs::create_dir_all(root.join("x")).unwrap();
        std::fs::write(root.join("x/.git"), "gitdir: elsewhere\n").unwrap();
        let items = scan(
            &[Root {
                path: root,
                prefix: Some("dev".to_string()),
            }],
            &ScanOptions::default(),
        )
        .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].path, "dev/x");
        assert_eq!(items[0].rel, "x");
    }
}
