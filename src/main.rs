//! `zut run hello.js`: load the modules, then run them.

mod graph;
mod jsc;
mod permissions;
mod runtime;
mod system;
mod wrap;

use anyhow::{Context, Result, bail};
use permissions::Permission;
use std::{env, process::ExitCode};

const USAGE: &str = "\
Zut, last alphabetically

Usage: zut run [flags] <file> [arguments for the program]

A program can't use any of these without its flag:
  --avec-fs    files, and the working directory
  --avec-env   environment variables
  --avec-tout  everything";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("zut! {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Vec<String>) -> Result<()> {
    let Some(("run", rest)) = arguments.split_first().map(|(word, rest)| (word.as_str(), rest))
    else {
        bail!("nothing to run\n\n{USAGE}");
    };

    // Our flags come before the file. Everything after it is for the program.
    let flags = rest.iter().take_while(|word| word.starts_with("--")).count();
    let (flags, rest) = rest.split_at(flags);
    let (file, arguments) =
        rest.split_first().with_context(|| format!("nothing to run\n\n{USAGE}"))?;

    let permissions = flags
        .iter()
        .map(|flag| {
            Permission::from_flag(flag).with_context(|| format!("unknown flag {flag}\n\n{USAGE}"))
        })
        .collect::<Result<Vec<_>>>()?
        .concat();

    permissions::allow(permissions);
    runtime::run(file, arguments)
}
