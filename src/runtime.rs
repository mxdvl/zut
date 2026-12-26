//! Runs a program, then keeps going until there is nothing to wait for.

use crate::{
    files::{self, FileOperation, Options},
    graph::{self, Module},
    jsc::{Context, Exception, Native, Value},
    wrap::Kind,
};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value as Json, json};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, VecDeque},
    env,
    io::Write as _,
    thread,
    time::{Duration, Instant},
};
use url::Url;

pub fn run(file: &str, options: Options) -> Result<()> {
    files::set_options(options);

    let context = Context::new();
    let mut modules = Vec::new();
    execute(&context, file, &mut modules)
        .map_err(|error| anyhow!(locate(&format!("{error:#}"), &modules)))
}

/// `modules` collects everything that was loaded, for `locate` to use later.
fn execute(context: &Context, file: &str, modules: &mut Vec<Module>) -> Result<()> {
    let prelude = Prelude::new(context)?;

    let entry = graph::entry(file)?;
    modules.extend(graph::load(&entry, &[])?);
    prelude.start(modules, &entry)?;
    prelude.call("watch", &[entry.as_str()])?;

    wait(&prelude, &entry, modules)?;

    match prelude.call("unfinished", &[])?.as_str() {
        "" => Ok(()),
        stuck => bail!("nothing left to do, but a top-level await is still waiting in {stuck}"),
    }
}

/// The event loop: deal with requests, sleep until the next timer, repeat.
fn wait(prelude: &Prelude, entry: &Url, modules: &mut Vec<Module>) -> Result<()> {
    let mut timers: BTreeSet<(Instant, u64)> = BTreeSet::new();

    loop {
        // Importing a module runs it, which can queue more requests.
        let mut requests = VecDeque::from(take_requests());
        while let Some(Request { id, action }) = requests.pop_front() {
            match action {
                Action::Sleep(delay) => {
                    timers.insert((Instant::now() + delay, id));
                }
                Action::CancelSleep => timers.retain(|(_, timer)| *timer != id),
                Action::Import { specifier, importer } => {
                    let id = id.to_string();
                    match import(prelude, entry, modules, &specifier, &importer) {
                        Ok(url) => prelude.call("finishImport", &[&id, url.as_str()])?,
                        Err(error) => {
                            prelude.call("refuseImport", &[&id, &format!("{error:#}")])?
                        }
                    };
                }
                Action::Fail(message) => bail!(message),
            }
            requests.extend(take_requests());
        }

        let Some((instant, id)) = timers.pop_first() else { return Ok(()) };
        thread::sleep(instant.saturating_duration_since(Instant::now()));
        prelude.call("wake", &[&id.to_string()])?;
    }
}

/// Handles `import()`: loads what's new, starts it, and says which module it was.
fn import(
    prelude: &Prelude,
    entry: &Url,
    modules: &mut Vec<Module>,
    specifier: &str,
    importer: &str,
) -> Result<Url> {
    let url = graph::resolve(specifier, &Url::parse(importer)?)?;
    let new = graph::load(&url, modules)?;
    prelude.start(&new, entry)?;
    modules.extend(new);
    Ok(url)
}

/// Something the prelude asked for, to be done once JavaScript has finished.
struct Request {
    id: u64,
    action: Action,
}

enum Action {
    Sleep(Duration),
    CancelSleep,
    Import { specifier: String, importer: String },
    Fail(String),
}

impl Action {
    fn parse(name: &str, arguments: &Json) -> Self {
        let text = |index: usize| arguments[index].as_str().unwrap_or_default().to_string();

        match name {
            "sleep" => {
                // Browsers cap delays too. This one is about 49 days.
                let delay = arguments[0].as_f64().unwrap_or(0.0).clamp(0.0, u32::MAX as f64);
                Self::Sleep(Duration::from_millis(delay as u64))
            }
            "cancelSleep" => Self::CancelSleep,
            "import" => Self::Import { specifier: text(0), importer: text(1) },
            "fail" => Self::Fail(text(0)),
            unknown => Self::Fail(format!("the prelude made an unknown request: {unknown}")),
        }
    }
}

thread_local! {
    /// JavaScript calls can't carry Rust state, so requests queue up here.
    static REQUESTS: RefCell<Vec<Request>> = const { RefCell::new(Vec::new()) };
}

fn take_requests() -> Vec<Request> {
    REQUESTS.take()
}

struct QueueRequest;

impl Native for QueueRequest {
    fn call(arguments: Vec<String>) -> String {
        if let [id, name, json] = arguments.as_slice() {
            let arguments = serde_json::from_str(json).unwrap_or_default();
            let request = Request {
                id: id.parse().unwrap_or_default(),
                action: Action::parse(name, &arguments),
            };
            REQUESTS.with_borrow_mut(|requests| requests.push(request));
        }
        String::new()
    }
}

struct Write;

impl Native for Write {
    fn call(arguments: Vec<String>) -> String {
        // Like Node, carry on if the reader has gone away (`zut run … | head`).
        let _ = match arguments.as_slice() {
            [stream, text] if stream == "stderr" => write!(std::io::stderr(), "{text}"),
            [_, text] => write!(std::io::stdout(), "{text}"),
            _ => Ok(()),
        };
        String::new()
    }
}

struct Exit;

impl Native for Exit {
    fn call(arguments: Vec<String>) -> String {
        let code = arguments.first().and_then(|code| code.parse().ok()).unwrap_or(0);
        std::process::exit(code)
    }
}

struct WorkingDirectory;

impl Native for WorkingDirectory {
    fn call(_: Vec<String>) -> String {
        env::current_dir().map(|path| path.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// The object that `js/prelude.js` returns.
struct Prelude<'c> {
    context: &'c Context,
    object: Value<'c>,
}

impl<'c> Prelude<'c> {
    fn new(context: &'c Context) -> Result<Self> {
        let run = |script: &str, name: &str, arguments: &[&Value<'c>]| {
            let function = context.evaluate(script, name)?;
            context.call(&function, arguments)
        };
        let write = context.function::<Write>("write");
        let exit = context.function::<Exit>("exit");
        let file = context.function::<FileOperation>("file");
        let cwd = context.function::<WorkingDirectory>("workingDirectory");
        let request = context.function::<QueueRequest>("request");

        let text = run(include_str!("js/text.js"), "zut:text", &[])?;
        let node =
            run(include_str!("js/node.js"), "zut:node", &[&text, &file, &write, &exit, &cwd])?;
        let object =
            run(include_str!("js/prelude.js"), "zut:prelude", &[&text, &node, &write, &request])?;

        context.on_unhandled_rejection(&context.property(&object, "onUnhandledRejection")?);
        Ok(Self { context, object })
    }

    /// Runs modules that are new to this context.
    fn start(&self, modules: &[Module], entry: &Url) -> Result<(), Exception> {
        for module in modules {
            self.define(module, module.url == *entry)?;
        }
        let ids: Json = modules.iter().map(|module| module.url.as_str()).collect();
        self.call("setUp", &[&ids.to_string()])?;
        self.call("run", &[&ids.to_string()])?;
        Ok(())
    }

    fn define(&self, module: &Module, is_entry: bool) -> Result<(), Exception> {
        let details = json!({
            "id": module.url,
            "main": is_entry,
            "kind": match module.wrapped.kind { Kind::Sync => "sync", Kind::Async => "async" },
            "dependencies": module.dependencies,
            "required": module.wrapped.required,
            "stars": module.wrapped.stars,
        });
        let body = self.context.evaluate(&module.wrapped.code, module.url.as_str())?;
        let define = self.context.property(&self.object, "define")?;
        self.context.call(&define, &[&body, &self.context.string(&details.to_string())])?;
        Ok(())
    }

    fn call(&self, name: &str, arguments: &[&str]) -> Result<String, Exception> {
        let function = self.context.property(&self.object, name)?;
        let arguments: Vec<Value> =
            arguments.iter().map(|text| self.context.string(text)).collect();
        let value = self.context.call(&function, &arguments.iter().collect::<Vec<_>>())?;
        Ok(self.context.text(&value))
    }
}

/// Rewrites positions in a stack trace to match the original source, and drops
/// the lines that are about Zut itself.
fn locate(error: &str, modules: &[Module]) -> String {
    let modules: HashMap<&str, &Module> =
        modules.iter().map(|module| (module.url.as_str(), module)).collect();

    error
        .lines()
        .filter(|line| {
            !line.contains("@zut:") && !line.starts_with("zut:") && !line.ends_with("[native code]")
        })
        .map(|line| locate_line(line, &modules).unwrap_or_else(|| line.to_string()))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// `even@file:///even.ts:3:9` becomes `    at even (file:///even.ts:5:3)`.
fn locate_line(line: &str, modules: &HashMap<&str, &Module>) -> Option<String> {
    let start = line.find("file:///")?;
    let mut parts = line[start..].rsplitn(3, ':');
    let column: u32 = parts.next()?.parse().ok()?;
    let row: u32 = parts.next()?.parse().ok()?;
    let url = parts.next()?;

    let map = &modules.get(url)?.source_map;
    let token = map.lookup_token_approx(&map.generate_lookup_table(), row - 1, column - 1)?;
    let position = format!("{url}:{}:{}", token.get_src_line() + 1, token.get_src_col() + 1);

    Some(match line[..start].trim_end_matches('@') {
        "" => format!("    at {position}"),
        function => format!("    at {function} ({position})"),
    })
}
