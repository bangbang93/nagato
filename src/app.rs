use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

use crate::model::{self, Report};
use crate::overlay::{self, Overlay};
use crate::render;
use crate::scan::{self, Root};

const INDEX_FILE: &str = "INDEX.md";
const CATALOG_FILE: &str = "catalog.json";

pub(crate) struct Paths {
    pub(crate) roots: Vec<Root>,
    pub(crate) home: PathBuf,
}

struct Built {
    overlay: Overlay,
    report: Report,
}

pub(crate) fn init(paths: &Paths) -> Result<String> {
    std::fs::create_dir_all(&paths.home)?;
    let overlay_path = paths.home.join(overlay::FILE);
    let mut out = String::new();
    if !overlay_path.exists() {
        std::fs::write(&overlay_path, overlay::skeleton(&paths.roots))
            .with_context(|| format!("写 {}", overlay_path.display()))?;
        out.push_str(&format!("已生成 {}\n", overlay_path.display()));
    }
    out.push_str(&update(paths)?);
    Ok(out)
}

pub(crate) fn update(paths: &Paths) -> Result<String> {
    let built = build(paths)?;
    let index_path = built
        .overlay
        .workspace
        .index
        .as_deref()
        .map(|p| paths.home.join(overlay::expand_tilde(p)))
        .unwrap_or_else(|| paths.home.join(INDEX_FILE));
    let md = render::markdown(&built.report, &paths.home.join(overlay::FILE));
    let json = render::catalog_json(&built.report)?;
    let wrote_index = write_if_changed(&index_path, &md)?;
    let wrote_catalog = write_if_changed(&paths.home.join(CATALOG_FILE), &json)?;
    let r = &built.report;
    let state = match (wrote_index, wrote_catalog) {
        (true, _) => "索引已更新",
        (false, true) => "catalog 已更新",
        (false, false) => "无变化",
    };
    Ok(format!(
        "{} 个仓库，{} 个 worktree；{} 待补，{} 已失效；{}",
        r.repo_count,
        r.worktree_count,
        r.todo.len(),
        r.missing.len(),
        state
    ))
}

pub(crate) fn build_report(paths: &Paths) -> Result<Report> {
    Ok(build(paths)?.report)
}

fn build(paths: &Paths) -> Result<Built> {
    let ov = overlay::load(&paths.home.join(overlay::FILE))?.unwrap_or_default();
    let opt = scan::ScanOptions {
        dirty: false,
        variant_dirs: ov.workspace.variant_dirs.clone(),
        variant_suffixes: ov.workspace.variant_suffixes.clone(),
    };
    let scanned = scan::scan(&paths.roots, &opt)?;
    let report = model::build(&paths.roots, &ov, &scanned, today());
    Ok(Built {
        overlay: ov,
        report,
    })
}

fn write_if_changed(path: &Path, content: &str) -> Result<bool> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == content) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content).with_context(|| format!("写 {}", path.display()))?;
    Ok(true)
}

fn today() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
