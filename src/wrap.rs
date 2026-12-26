//! Turns one module into a generator function that JavaScriptCore can evaluate.
//!
//! ```js
//! import { odd } from "./odd.js";
//! export function even(n) { return n === 0 ? true : odd(n - 1); }
//! ```
//!
//! becomes
//!
//! ```js
//! (function* ($export, $meta, $0) { "use strict"; $export({ "even": () => even }); yield;
//! function even(n) { return n === 0 ? true : (0, $0.odd)(n - 1); }
//! })
//! ```
//!
//! Running up to `yield` sets the module up; running past it executes the body.
//! Imports are read through `$0` every time, which is what keeps them live.

use anyhow::{Result, bail};
use oxc::{
    allocator::Allocator,
    ast::{AstKind, ast::*},
    ast_visit::{Visit, walk},
    parser::Parser,
    semantic::{Scoping, SemanticBuilder, SymbolId},
    span::{GetSpan, SourceType, Span},
    syntax::identifier::is_identifier_name,
};
use std::{collections::HashMap, iter};

pub struct Wrapped {
    pub code: String,
    pub kind: Kind,
    /// What the module imports from, without duplicates. `$0` is the first.
    pub specifiers: Vec<String>,
    /// Names that must exist, with the index of the specifier they come from.
    pub required: Vec<(usize, String)>,
    /// Indices of the specifiers in `export * from "…"`.
    pub stars: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Sync,
    /// The module uses top-level await.
    Async,
}

pub fn wrap(code: &str) -> Result<Wrapped> {
    let allocator = Allocator::default();
    let program = Parser::new(&allocator, code, SourceType::mjs()).parse().program;
    let scoping = SemanticBuilder::new().build(&program).semantic.into_scoping();

    let links = Links::read(&program, &scoping);
    let mut rewriter = Rewriter {
        scoping: &scoping,
        imports: &links.imports,
        function_depth: 0,
        kind: Kind::Sync,
        has_dynamic_import: false,
        edits: Vec::new(),
    };
    rewriter.visit_program(&program);

    if rewriter.has_dynamic_import {
        bail!("import() isn't supported yet");
    }

    let keyword = match rewriter.kind {
        Kind::Sync => "function*",
        Kind::Async => "async function*",
    };
    let parameters: String =
        (0..links.specifiers.len()).map(|index| format!(", ${index}")).collect();
    let exports = links
        .exports
        .iter()
        .map(|(name, value)| format!("{}: () => {value}", quote(name)))
        .collect::<Vec<_>>()
        .join(", ");
    let body = apply(code, links.edits.into_iter().chain(rewriter.edits).collect());

    // Everything we add sits on the first line, so line numbers stay correct.
    Ok(Wrapped {
        code: format!(
            "({keyword} ($export, $meta{parameters}) {{ \"use strict\"; $export({{ {exports} }}); yield; {body}\n}})"
        ),
        kind: rewriter.kind,
        specifiers: links.specifiers,
        required: links.required,
        stars: links.stars,
    })
}

/// Replaces the text at `span`.
struct Edit {
    span: Span,
    text: String,
}

fn apply(code: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|edit| edit.span.start);

    let ends = iter::once(0).chain(edits.iter().map(|edit| edit.span.end as usize));
    let kept: String = ends
        .zip(&edits)
        .map(|(from, edit)| format!("{}{}", &code[from..edit.span.start as usize], edit.text))
        .collect();
    let last = edits.last().map_or(0, |edit| edit.span.end as usize);

    kept + &code[last..]
}

/// Everything the module's `import` and `export` statements say.
#[derive(Default)]
struct Links {
    specifiers: Vec<String>,
    required: Vec<(usize, String)>,
    stars: Vec<usize>,
    /// Each imported binding, and the expression that reads it.
    imports: HashMap<SymbolId, String>,
    /// Each exported name, and the expression that reads it.
    exports: Vec<(String, String)>,
    edits: Vec<Edit>,
}

impl Links {
    fn read(program: &Program, scoping: &Scoping) -> Self {
        let mut links = Self::default();

        // Imports are hoisted, and an export may mention one declared below it.
        for statement in &program.body {
            if let Statement::ImportDeclaration(import) = statement {
                links.import(import);
            }
        }
        for statement in &program.body {
            match statement {
                Statement::ExportDeclaration(export) => links.export_declaration(export),
                Statement::ExportFromDeclaration(export) => links.export_from(export),
                Statement::ExportNamedDeclaration(export) => links.export_named(export, scoping),
                Statement::ExportDefaultDeclaration(export) => links.export_default(export),
                Statement::ExportAllDeclaration(export) => links.export_all(export),
                _ => {}
            }
        }
        links
    }

    fn import(&mut self, import: &ImportDeclaration) {
        let index = self.specifier(&import.source);
        self.remove(import.span);

        for specifier in import.specifiers.iter().flatten() {
            let expression = match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(named) => {
                    self.require(index, &named.imported.name())
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                    self.require(index, "default")
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(_) => format!("${index}"),
            };
            self.imports.insert(specifier.local().symbol_id(), expression);
        }
    }

    /// `export const answer = 42;`
    fn export_declaration(&mut self, export: &ExportDeclaration) {
        let names = declared_names(&export.declaration);
        self.exports.extend(names.into_iter().map(|name| (name.clone(), name)));
        self.remove(Span::new(export.span.start, export.declaration.span().start));
    }

    /// `export { a as b };`
    fn export_named(&mut self, export: &ExportNamedDeclaration, scoping: &Scoping) {
        self.remove(export.span);

        for specifier in &export.specifiers {
            let local = specifier.local.name();
            // `a` may itself have been imported.
            let expression = scoping
                .get_root_binding(local.into())
                .and_then(|symbol| self.imports.get(&symbol).cloned())
                .unwrap_or_else(|| local.to_string());
            self.exports.push((specifier.exported.name().to_string(), expression));
        }
    }

    /// `export { a as b } from "./a.js";`
    fn export_from(&mut self, export: &ExportFromDeclaration) {
        let index = self.specifier(&export.source);
        self.remove(export.span);

        for specifier in &export.specifiers {
            let expression = self.require(index, &specifier.local.name());
            self.exports.push((specifier.exported.name().to_string(), expression));
        }
    }

    fn export_default(&mut self, export: &ExportDefaultDeclaration) {
        let start = export.declaration.span().start;
        let prefix = Span::new(export.span.start, start);

        // Where to add a name, for `export default function () {}`.
        let (name, unnamed_at) = match &export.declaration {
            ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                (function.id.as_ref(), Some(function.params.span.start))
            }
            ExportDefaultDeclarationKind::ClassDeclaration(class) => {
                (class.id.as_ref(), Some(class.span.start + "class".len() as u32))
            }
            _ => (None, None),
        };

        let local = match (name, unnamed_at) {
            (Some(name), _) => {
                self.remove(prefix);
                name.name.to_string()
            }
            (None, Some(position)) => {
                self.remove(prefix);
                self.replace(Span::new(position, position), " $default");
                "$default".to_string()
            }
            (None, None) => {
                self.replace(prefix, "const $default = ");
                "$default".to_string()
            }
        };
        self.exports.push(("default".to_string(), local));
    }

    fn export_all(&mut self, export: &ExportAllDeclaration) {
        let index = self.specifier(&export.source);
        self.remove(export.span);

        match &export.exported {
            Some(name) => self.exports.push((name.name().to_string(), format!("${index}"))),
            None => self.stars.push(index),
        }
    }

    fn specifier(&mut self, source: &StringLiteral) -> usize {
        let source = source.value.display().to_string();
        let known = self.specifiers.iter().position(|known| *known == source);
        known.unwrap_or_else(|| {
            self.specifiers.push(source);
            self.specifiers.len() - 1
        })
    }

    fn require(&mut self, index: usize, name: &str) -> String {
        self.required.push((index, name.to_string()));
        match is_identifier_name(name) {
            true => format!("${index}.{name}"),
            false => format!("${index}[{}]", quote(name)),
        }
    }

    fn remove(&mut self, span: Span) {
        self.replace(span, "");
    }

    fn replace(&mut self, span: Span, text: &str) {
        self.edits.push(Edit { span, text: text.to_string() });
    }
}

fn declared_names(declaration: &Declaration) -> Vec<String> {
    match declaration {
        Declaration::VariableDeclaration(variables) => variables
            .declarations
            .iter()
            .flat_map(|variable| variable.id.get_binding_identifiers())
            .map(|identifier| identifier.name.to_string())
            .collect(),
        _ => declaration.id().map(|id| id.name.to_string()).into_iter().collect(),
    }
}

/// Points uses of imported names at the module they came from.
struct Rewriter<'s> {
    scoping: &'s Scoping,
    imports: &'s HashMap<SymbolId, String>,
    function_depth: usize,
    kind: Kind,
    has_dynamic_import: bool,
    edits: Vec<Edit>,
}

impl Rewriter<'_> {
    fn imported(&self, identifier: &IdentifierReference) -> Option<String> {
        let symbol = self.scoping.get_reference(identifier.reference_id()).symbol_id()?;
        self.imports.get(&symbol).cloned()
    }

    fn replace(&mut self, span: Span, text: String) {
        self.edits.push(Edit { span, text });
    }

    /// `odd(1)` becomes `(0, $0.odd)(1)`, so that `odd` isn't given `$0` as `this`.
    fn rewrite_callee(&mut self, callee: &Expression) -> bool {
        let Expression::Identifier(identifier) = callee else { return false };
        let Some(expression) = self.imported(identifier) else { return false };
        self.replace(identifier.span, format!("(0, {expression})"));
        true
    }

    fn found_await(&mut self) {
        if self.function_depth == 0 {
            self.kind = Kind::Async;
        }
    }
}

impl<'a> Visit<'a> for Rewriter<'_> {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        if matches!(kind, AstKind::Function(_) | AstKind::ArrowFunctionExpression(_)) {
            self.function_depth += 1;
        }
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        if matches!(kind, AstKind::Function(_) | AstKind::ArrowFunctionExpression(_)) {
            self.function_depth -= 1;
        }
    }

    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        if let Some(expression) = self.imported(identifier) {
            self.replace(identifier.span, expression);
        }
    }

    fn visit_object_property(&mut self, property: &ObjectProperty<'a>) {
        // `{ odd }` becomes `{ odd: $0.odd }`.
        if property.shorthand
            && let Expression::Identifier(identifier) = &property.value
            && let Some(expression) = self.imported(identifier)
        {
            return self.replace(property.span, format!("{}: {expression}", identifier.name));
        }
        walk::walk_object_property(self, property);
    }

    fn visit_call_expression(&mut self, call: &CallExpression<'a>) {
        match self.rewrite_callee(&call.callee) {
            true => self.visit_arguments(&call.arguments),
            false => walk::walk_call_expression(self, call),
        }
    }

    fn visit_tagged_template_expression(&mut self, tagged: &TaggedTemplateExpression<'a>) {
        match self.rewrite_callee(&tagged.tag) {
            true => self.visit_template_literal(&tagged.quasi),
            false => walk::walk_tagged_template_expression(self, tagged),
        }
    }

    // `Links` has already dealt with `export { a }`.
    fn visit_export_named_declaration(&mut self, _: &ExportNamedDeclaration<'a>) {}

    fn visit_await_expression(&mut self, expression: &AwaitExpression<'a>) {
        self.found_await();
        walk::walk_await_expression(self, expression);
    }

    fn visit_for_of_statement(&mut self, statement: &ForOfStatement<'a>) {
        if statement.r#await {
            self.found_await();
        }
        walk::walk_for_of_statement(self, statement);
    }

    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::AwaitUsing {
            self.found_await();
        }
        walk::walk_variable_declaration(self, declaration);
    }

    fn visit_import_meta(&mut self, meta: &ImportMeta) {
        self.replace(meta.span, "$meta".to_string());
    }

    fn visit_import_expression(&mut self, _: &ImportExpression<'a>) {
        self.has_dynamic_import = true;
    }
}

fn quote(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}
