use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const FILE: &str = "nagato.toml";

/// `nagato.toml`：人维护的说明层。顶层每个表（除 `workspace`、`section`）是一个条目，key 为相对工作区根目录的路径。
#[derive(Debug, Default, Deserialize)]
pub struct Overlay {
    #[serde(default)]
    pub workspace: Workspace,
    #[serde(default, rename = "section")]
    pub sections: Vec<Section>,
    #[serde(default, flatten)]
    pub entries: toml::Table,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Workspace {
    /// 单根的简写；与 `roots` 不能同时出现
    pub root: Option<String>,
    /// 仅在通过 `--home` / `$NAGATO_HOME` 指定 home 时生效
    pub roots: Vec<RootSpec>,
    pub title: Option<String>,
    pub preamble: Option<String>,
    /// 相对 home 的路径；默认 `<home>/INDEX.md`
    pub index: Option<String>,
    pub variant_dirs: Vec<String>,
    pub variant_suffixes: Vec<String>,
    /// 这些 host 的远端在备注里省略前缀，只写 `group/repo`
    pub hide_remote_hosts: Vec<String>,
}

impl Workspace {
    pub fn root_specs(&self) -> Result<Vec<RootSpec>> {
        if self.root.is_some() && !self.roots.is_empty() {
            anyhow::bail!("nagato.toml 的 [workspace] 里 root 与 roots 不能同时出现");
        }
        Ok(match &self.root {
            Some(path) => vec![RootSpec {
                path: path.clone(),
                name: None,
            }],
            None => self.roots.clone(),
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RootSpec {
    pub path: String,
    /// 有 name 的根，条目路径以 `name/` 开头
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Section {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub section: Option<String>,
    pub desc: Option<String>,
    pub aliases: Vec<String>,
    pub note: Option<String>,
}

pub fn load(path: &Path) -> Result<Option<Overlay>> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("读 {}", path.display())),
    };
    let overlay: Overlay =
        toml::from_str(&text).with_context(|| format!("解析 {}", path.display()))?;
    Ok(Some(overlay))
}

pub fn expand_tilde(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(p),
    }
}

pub fn skeleton(roots: &[crate::scan::Root]) -> String {
    let title = roots
        .first()
        .and_then(|r| r.path.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "workspace".to_string());
    let roots = roots
        .iter()
        .map(|r| format!("{{ path = \"{}\" }}", r.path.display()))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"# NAGATO overlay：人只改这个文件，INDEX.md 与 catalog.json 是生成物。
# 一仓库一段，key 是相对工作区根目录的路径。字段都可省略：
#   section = 所属 section 的 id；desc = 一句话说明；aliases = 口语名；note = 备注

[workspace]
roots = [{roots}]
# 多个根时给需要区分的那个加 name，条目路径就以 `name/` 开头：
# roots = [{{ path = "~/code" }}, {{ path = "~/oss", name = "oss" }}]
title = "{title}"
# preamble = """给 agent 的规则，原样出现在 INDEX.md 开头"""
# variant_dirs = ["forks"]
# variant_suffixes = ["-ee"]
# hide_remote_hosts = ["gitlab.example.com"]

[[section]]
id = "main"
title = "仓库"

# ["path/to/repo"]
# section = "main"
# desc = "一句话说明"
# aliases = ["口语名"]
# note = "备注"
"#,
        roots = roots,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_keep_file_order_and_defaults() {
        let text = r#"
[workspace]
title = "demo"

[[section]]
id = "a"
title = "A"

["x/y"]
desc = "first"

["z"]
desc = "second"
aliases = ["zee"]
"#;
        let ov: Overlay = toml::from_str(text).unwrap();
        let keys: Vec<&str> = ov.entries.keys().map(String::as_str).collect();
        assert_eq!(keys, vec!["x/y", "z"]);
        let z: Entry = ov.entries["z"].clone().try_into().unwrap();
        assert_eq!(z.aliases, vec!["zee"]);
        assert_eq!(ov.workspace.variant_dirs, Vec::<String>::new());
        assert!(ov.workspace.root_specs().unwrap().is_empty());
    }

    #[test]
    fn root_and_roots_are_mutually_exclusive() {
        let text = r#"
[workspace]
root = "~/code"
roots = [{ path = "~/oss" }]
"#;
        let ov: Overlay = toml::from_str(text).unwrap();
        assert!(ov.workspace.root_specs().is_err());

        let text = r#"
[workspace]
roots = [{ path = "~/code" }, { path = "~/oss", name = "oss" }]
"#;
        let ov: Overlay = toml::from_str(text).unwrap();
        let specs = ov.workspace.root_specs().unwrap();
        assert_eq!(specs.len(), 2);
        assert_eq!(specs[0].name, None);
        assert_eq!(specs[1].name.as_deref(), Some("oss"));
    }
}
