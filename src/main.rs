mod app;
mod cli;
mod git;
mod model;
mod overlay;
mod render;
mod resolve;
mod scan;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::run(cli::Cli::parse()) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("nagato: {err:#}");
            ExitCode::from(2)
        }
    }
}
