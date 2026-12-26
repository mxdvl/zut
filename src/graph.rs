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

/// The `node:` ones hold only what Gleam's test runner needs. They aren't the
/// start of Node compatibility.
const BUILT_INS: [&str; 3] = ["zut:fs", "node:fs", "node:fs/promises"];

pub struct Module {
    pub url: Url,
    /// The URLs of the modules this one imports, in source order.
    pub dependencies: Vec<Url>,
    pub wrapped: wrap::Wrapped,
    pub source_map: SourceMap<'static>,
}

/// The URL of the file named on the command line.
pub fn entry(file: &str) -> Result<Url> {
    let path = fs::canonicalize(file).with_context(|| format!("can't find {file}"))?;
    Ok(Url::from_file_path(path).expect("canonical paths are absolute"))
}

/// Reads `url` and what it imports, except for modules already in `loaded`.
///
/// Returns them in the order they should run, so `url` itself comes last.
pub fn load(url: &Url, loaded: &[Module]) -> Result<Vec<Module>> {
    let mut seen = loaded.iter().map(|module| module.url.clone()).collect();
    let mut modules = Vec::new();
    visit(url, &mut seen, &mut modules)?;
    Ok(modules)
}

fn visit(url: &Url, seen: &mut HashSet<Url>, modules: &mut Vec<Module>) -> Result<()> {
    if url.scheme() != "file" || !seen.insert(url.clone()) {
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
    let wrapped = wrap::wrap(&stripped.code);
    let dependencies = wrapped
        .specifiers
        .iter()
        .map(|specifier| resolve(specifier, url))
        .collect::<Result<_>>()?;

    Ok(Module { url: url.clone(), dependencies, wrapped, source_map: stripped.source_map })
}

pub fn resolve(specifier: &str, importer: &Url) -> Result<Url> {
    if BUILT_INS.contains(&specifier) {
        return Ok(Url::parse(specifier)?);
    }
    if ["zut:", "node:"].iter().any(|scheme| specifier.starts_with(scheme)) {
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
