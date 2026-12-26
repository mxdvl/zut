//! Finds every module the entry file needs, and the order to run them in.
//!
//! The order is depth-first: a module comes after the ones it imports. In a
//! cycle that can't hold for everyone, so whichever module is reached first
//! simply comes later. See `run` in `js/prelude.js` for why that is enough.

use crate::{strip, wrap};
use anyhow::{Context, Result, bail};
use oxc_sourcemap::SourceMap;
use std::{collections::HashSet, fs, path::Path};
use url::Url;

const BUILT_INS: [&str; 1] = ["zut:fs"];

pub struct Module {
    pub url: Url,
    /// The URLs of the modules this one imports, in source order.
    pub dependencies: Vec<Url>,
    pub wrapped: wrap::Wrapped,
    pub source_map: SourceMap<'static>,
}

/// Returns the modules in the order they should run: the entry is last.
pub fn load(entry: &str) -> Result<Vec<Module>> {
    let path = fs::canonicalize(entry).with_context(|| format!("can't find {entry}"))?;
    let url = Url::from_file_path(path).expect("canonical paths are absolute");

    let mut modules = Vec::new();
    visit(&url, &mut HashSet::new(), &mut modules)?;
    Ok(modules)
}

fn visit(url: &Url, seen: &mut HashSet<Url>, modules: &mut Vec<Module>) -> Result<()> {
    if url.scheme() == "zut" || !seen.insert(url.clone()) {
        return Ok(());
    }

    let module = read(url).with_context(|| format!("in {url}"))?;
    for dependency in &module.dependencies {
        visit(dependency, seen, modules)?;
    }
    modules.push(module);
    Ok(())
}

fn read(url: &Url) -> Result<Module> {
    let path = url.to_file_path().expect("only file URLs are read");
    let source = fs::read_to_string(&path).context("can't read the file")?;
    let stripped = strip::strip(&source, &path)?;
    let wrapped = wrap::wrap(&stripped.code)?;
    let dependencies = wrapped
        .specifiers
        .iter()
        .map(|specifier| resolve(specifier, url))
        .collect::<Result<_>>()?;

    Ok(Module { url: url.clone(), dependencies, wrapped, source_map: stripped.source_map })
}

fn resolve(specifier: &str, importer: &Url) -> Result<Url> {
    if BUILT_INS.contains(&specifier) {
        return Ok(Url::parse(specifier)?);
    }
    if specifier.starts_with("zut:") {
        bail!("there is no built-in module called {specifier}");
    }
    if !["./", "../", "/", "file:"].iter().any(|prefix| specifier.starts_with(prefix)) {
        bail!("can't import \"{specifier}\": use a relative path or a zut: module");
    }

    let url = importer.join(specifier)?;
    let path = url.to_file_path().ok().context("not a file path")?;
    let path = canonical_file(&path).with_context(|| format!("can't find \"{specifier}\""))?;
    Ok(Url::from_file_path(path).expect("canonical paths are absolute"))
}

fn canonical_file(path: &Path) -> Result<std::path::PathBuf> {
    let path = fs::canonicalize(path)?;
    if !path.is_file() {
        bail!("it isn't a file");
    }
    Ok(path)
}
