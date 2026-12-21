mod git;
mod model;
mod overlay;
mod render;
mod resolve;
mod scan;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::model::Report;
use crate::overlay::Overlay;
use crate::scan::Root;

/// NAGATO — Nagato Always Gets All Trees Organized.
#[derive(Parser)]
#[command(name = "nagato", version, about)]
struct Cli {
    /// 工作区根目录（直接包含各仓库的文件夹），可重复
    #[arg(long, global = true, value_name = "DIR", action = clap::ArgAction::Append)]
    root: Vec<PathBuf>,
    /// nagato.toml、INDEX.md、catalog.json 所在目录
    #[arg(long, global = true, value_name = "DIR")]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// 扫描工作区，生成 nagato.toml 骨架（已存在则保留）与索引
    Init,
    /// 重新扫描并重写索引；内容没变则不写文件
    Update,
    /// 给调度器用：有待补或已失效就打印清单，否则无输出
    Check,
    /// 按短语找仓库：匹配路径、说明、别名、备注
    Resolve { phrase: String },
    /// 只看待补队列，附上可粘进 nagato.toml 的片段
    Todo,
}

const OVERLAY_FILE: &str = "nagato.toml";
const INDEX_FILE: &str = "INDEX.md";
const CATALOG_FILE: &str = "catalog.json";

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("nagato: {err:#}");
            ExitCode::from(2)
        }
    }
}

struct Paths {
    roots: Vec<Root>,
    home: PathBuf,
}

struct Built {
    overlay: Overlay,
    report: Report,
}

fn run(cli: Cli) -> Result<ExitCode> {
    let paths = resolve_paths(&cli)?;
    for root in &paths.roots {
        if !root.path.is_dir() {
            bail!("工作区根目录不存在：{}", root.path.display());
        }
    }
    match cli.command {
        Command::Init => {
            std::fs::create_dir_all(&paths.home)?;
            let overlay_path = paths.home.join(OVERLAY_FILE);
            if !overlay_path.exists() {
                std::fs::write(&overlay_path, overlay::skeleton(&paths.roots))
                    .with_context(|| format!("写 {}", overlay_path.display()))?;
                println!("已生成 {}", overlay_path.display());
            }
            println!("{}", update(&paths)?);
        }
        Command::Update => println!("{}", update(&paths)?),
        Command::Check => {
            let built = build(&paths)?;
            print(&render::check_report(&built.report));
        }
        Command::Resolve { phrase } => {
            let built = build(&paths)?;
            let hits = resolve::resolve(&built.report, &phrase);
            if hits.is_empty() {
                return Ok(ExitCode::from(1));
            }
            let mut out = String::new();
            for hit in hits {
                out.push_str(&format!("`{}`\t{}\n", hit.path, hit.desc));
            }
            print(&out);
        }
        Command::Todo => {
            let built = build(&paths)?;
            print(&render::todo(&built.report));
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// 下游关闭管道（`| head`）时静默退出，而不是 panic。
fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let result = out.write_all(text.as_bytes()).and_then(|_| out.flush());
    if result.is_err_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe) {
        std::process::exit(0);
    }
}

/// 根目录来源按优先级：--root > $NAGATO_ROOT（按路径分隔符拆分）> overlay 的 roots / root > 当前目录。
/// 只有 overlay 里的根能带 name；多个根时 home 不能靠默认值。
fn resolve_paths(cli: &Cli) -> Result<Paths> {
    let cwd = std::env::current_dir()?;
    let flag_roots: Vec<PathBuf> = if cli.root.is_empty() {
        std::env::var_os("NAGATO_ROOT")
            .map(|v| std::env::split_paths(&v).collect())
            .unwrap_or_default()
    } else {
        cli.root.clone()
    };
    let explicit_home = cli
        .home
        .clone()
        .or_else(|| std::env::var_os("NAGATO_HOME").map(PathBuf::from));
    let home = explicit_home.clone().unwrap_or_else(|| {
        flag_roots
            .first()
            .cloned()
            .unwrap_or(cwd.clone())
            .join(".nagato")
    });
    let overlay = overlay::load(&home.join(OVERLAY_FILE))?;

    let roots = if !flag_roots.is_empty() {
        flag_roots
            .into_iter()
            .map(|p| Root {
                path: p.canonicalize().unwrap_or(p),
                prefix: None,
            })
            .collect::<Vec<_>>()
    } else if let Some(specs) = overlay
        .as_ref()
        .map(|ov| ov.workspace.root_specs())
        .transpose()?
        .filter(|s| !s.is_empty())
    {
        specs
            .into_iter()
            .map(|spec| {
                let path = expand_tilde(&spec.path);
                Ok(Root {
                    path: path.canonicalize().unwrap_or(path),
                    prefix: spec.name.filter(|n| !n.is_empty()),
                })
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        vec![Root {
            path: cwd,
            prefix: None,
        }]
    };
    if roots.len() > 1 && explicit_home.is_none() {
        bail!("多个根目录时请用 --home 或 $NAGATO_HOME 指定 home");
    }
    Ok(Paths { roots, home })
}

fn expand_tilde(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(p),
    }
}

fn build(paths: &Paths) -> Result<Built> {
    let ov = overlay::load(&paths.home.join(OVERLAY_FILE))?.unwrap_or_default();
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

fn update(paths: &Paths) -> Result<String> {
    let built = build(paths)?;
    let index_path = built
        .overlay
        .workspace
        .index
        .as_deref()
        .map(|p| paths.home.join(expand_tilde(p)))
        .unwrap_or_else(|| paths.home.join(INDEX_FILE));
    let md = render::markdown(&built.report, &paths.home.join(OVERLAY_FILE));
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
