//! `zut run hello.ts`: load the modules, then run them.

mod graph;
mod jsc;
mod runtime;
mod strip;
mod wrap;

use anyhow::{Result, bail};
use runtime::{Options, Permission};
use std::{env, process::ExitCode};

const USAGE: &str = "\
zut, last alphabetically

Usage: zut run [--allow-write] <file>";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("zut! {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<()> {
    let (flags, words): (Vec<&str>, Vec<&str>) =
        args.iter().map(String::as_str).partition(|arg| arg.starts_with("--"));

    if let Some(unknown) = flags.iter().find(|flag| **flag != "--allow-write") {
        bail!("unknown flag {unknown}\n\n{USAGE}");
    }

    let write = match flags.contains(&"--allow-write") {
        true => Permission::Allowed,
        false => Permission::Denied,
    };

    match words.as_slice() {
        ["run", file] => runtime::run(&graph::load(file)?, Options { write }),
        _ => bail!("nothing to run\n\n{USAGE}"),
    }
}
