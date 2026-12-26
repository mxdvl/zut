//! TypeScript in, JavaScript out, with a source map to find the way back.

use anyhow::{Context, Result, bail};
use oxc::{
    allocator::Allocator,
    codegen::{Codegen, CodegenOptions},
    diagnostics::OxcDiagnostic,
    parser::Parser,
    semantic::SemanticBuilder,
    span::SourceType,
    transformer::{TransformOptions, Transformer},
};
use oxc_sourcemap::SourceMap;
use std::path::Path;

pub struct Stripped {
    pub code: String,
    pub source_map: SourceMap<'static>,
}

pub fn strip(source: &str, path: &Path) -> Result<Stripped> {
    let source_type = match path.extension().and_then(|extension| extension.to_str()) {
        Some("ts" | "mts") => SourceType::ts(),
        Some("js" | "mjs") => SourceType::mjs(),
        _ => bail!("only .ts, .mts, .js and .mjs files can run"),
    };

    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, source, source_type).parse();
    check(parsed.diagnostics, source)?;

    let mut program = parsed.program;
    program.hashbang = None;

    let analysed =
        SemanticBuilder::new().with_check_syntax_error(true).with_enum_eval(true).build(&program);
    check(analysed.diagnostics, source)?;

    if source_type.is_typescript() {
        let transformed = Transformer::new(&allocator, path, &TransformOptions::default())
            .build_with_scoping(analysed.semantic.into_scoping(), &mut program);
        check(transformed.diagnostics, source)?;
    }

    let options =
        CodegenOptions { source_map_path: Some(path.to_path_buf()), ..CodegenOptions::default() };
    let printed = Codegen::new().with_options(options).build(&program);

    Ok(Stripped {
        code: printed.code,
        source_map: printed.map.context("no source map was generated")?.into_owned(),
    })
}

fn check(diagnostics: impl IntoIterator<Item = OxcDiagnostic>, source: &str) -> Result<()> {
    let messages: Vec<String> =
        diagnostics.into_iter().map(|error| describe(&error, source)).collect();

    match messages.is_empty() {
        true => Ok(()),
        false => bail!("{}", messages.join("\n")),
    }
}

/// "3:14 Unexpected token", or just the message when there is no position.
fn describe(error: &OxcDiagnostic, source: &str) -> String {
    let start = error.labels.first().map(|label| label.offset());

    match start.and_then(|offset| source.get(..offset as usize)) {
        Some(before) => {
            let line = before.matches('\n').count() + 1;
            let column = before.chars().rev().take_while(|c| *c != '\n').count() + 1;
            format!("{line}:{column} {}", error.message)
        }
        None => error.message.to_string(),
    }
}
