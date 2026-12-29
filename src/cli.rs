use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::app::{Paths, build_report, init, update};
use crate::overlay;
use crate::render;
use crate::resolve;
use crate::scan::Root;

/// NAGATO — Nagato Always Gets All Trees Organized.
#[derive(Parser)]
#[command(name = "nagato", version, about)]
pub(crate) struct Cli {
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

pub(crate) fn run(cli: Cli) -> Result<ExitCode> {
    let paths = resolve_paths(&cli)?;
    for root in &paths.roots {
        if !root.path.is_dir() {
            bail!("工作区根目录不存在：{}", root.path.display());
        }
    }
    match cli.command {
        Command::Init => println!("{}", init(&paths)?),
        Command::Update => println!("{}", update(&paths)?),
        Command::Check => print(&render::check_report(&build_report(&paths)?)),
        Command::Resolve { phrase } => {
            let hits = resolve::resolve(&build_report(&paths)?, &phrase);
            if hits.is_empty() {
                return Ok(ExitCode::from(1));
            }
            let mut out = String::new();
            for hit in hits {
                out.push_str(&format!("`{}`\t{}\n", hit.path, hit.desc));
            }
            print(&out);
        }
        Command::Todo => print(&render::todo(&build_report(&paths)?)),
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
    let overlay = overlay::load(&home.join(overlay::FILE))?;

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
                let path = overlay::expand_tilde(&spec.path);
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
