//! Runs a list of modules, then keeps going until there is nothing to wait for.

use crate::{
    files::{self, FileOperation, OPTIONS, Outcome},
    graph::{self, Module},
    jsc::{Context, Exception, Native, Value},
    wrap::Kind,
};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value as Json, json};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, VecDeque},
    io::Write as _,
    time::Duration,
};
use tokio::{task::JoinSet, time::Instant};
use url::Url;

#[derive(Clone, Copy, PartialEq)]
pub enum Permission {
    Allowed,
    Denied,
}

#[derive(Clone, Copy)]
pub struct Options {
    pub read: Permission,
    pub write: Permission,
}

pub fn run(file: &str, options: Options) -> Result<()> {
    OPTIONS.set(options);

    let context = Context::new();
    let mut modules = Vec::new();
    let outcome = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(execute(&context, file, &mut modules));

    outcome.map_err(|error| anyhow!(locate(&format!("{error:#}"), &modules)))
}

/// `modules` collects everything that was loaded, for `locate` to use later.
async fn execute(context: &Context, file: &str, modules: &mut Vec<Module>) -> Result<()> {
    let prelude = Prelude::new(context)?;

    let entry = graph::entry(file)?;
    modules.extend(graph::load(&entry, &[])?);
    prelude.start(modules, &entry)?;
    prelude.call("watch", &[&context.string(entry.as_str())])?;

    wait(&prelude, &entry, modules).await?;

    match prelude.call("unfinished", &[])?.as_str() {
        "" => Ok(()),
        stuck => bail!("nothing left to do, but a top-level await is still waiting in {stuck}"),
    }
}

/// The event loop.
async fn wait(prelude: &Prelude<'_>, entry: &Url, modules: &mut Vec<Module>) -> Result<()> {
    let mut timers: BTreeSet<(Instant, u64)> = BTreeSet::new();
    let mut jobs: JoinSet<(u64, Outcome)> = JoinSet::new();

    loop {
        // Importing a module runs it, which can queue more requests.
        let mut requests = VecDeque::from(take_requests());
        while let Some(request) = requests.pop_front() {
            let id = request.id;
            match request.operation()? {
                Operation::Sleep(delay) => {
                    timers.insert((Instant::now() + delay, id));
                }
                Operation::CancelSleep => timers.retain(|(_, timer)| *timer != id),
                Operation::Import { specifier, importer } => {
                    match import(prelude, entry, modules, &specifier, &importer) {
                        Ok(url) => prelude.finish_import(id, &url)?,
                        Err(error) => prelude.settle(id, Err(format!("{error:#}")))?,
                    }
                }
                Operation::File(file) => {
                    jobs.spawn(async move { (id, file.run().await) });
                }
                Operation::Fail(message) => bail!(message),
            }
            requests.extend(take_requests());
        }

        let next_timer = timers.first().copied();
        if next_timer.is_none() && jobs.is_empty() {
            return Ok(());
        }

        let (id, outcome) = tokio::select! {
            Some(job) = jobs.join_next() => job?,
            timer = sleep_until(next_timer), if next_timer.is_some() => {
                timers.pop_first();
                (timer, Ok(Json::Null))
            }
        };
        prelude.settle(id, outcome)?;
    }
}

async fn sleep_until(timer: Option<(Instant, u64)>) -> u64 {
    let (instant, id) = timer.expect("only polled when there is a timer");
    tokio::time::sleep_until(instant).await;
    id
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

enum Operation {
    Sleep(Duration),
    CancelSleep,
    Import { specifier: String, importer: String },
    File(FileOperation),
    Fail(String),
}

/// A call to `request` in the prelude.
struct Request {
    id: u64,
    name: String,
    arguments: Json,
}

impl Request {
    fn operation(self) -> Result<Operation> {
        let text = |index: usize| self.arguments[index].as_str().unwrap_or_default().to_string();

        Ok(match self.name.as_str() {
            "sleep" => {
                // Browsers cap delays too. This one is about 49 days.
                let delay = self.arguments[0].as_f64().unwrap_or(0.0).clamp(0.0, u32::MAX as f64);
                Operation::Sleep(Duration::from_millis(delay as u64))
            }
            "cancelSleep" => Operation::CancelSleep,
            "import" => Operation::Import { specifier: text(0), importer: text(1) },
            "readTextFile" => Operation::File(FileOperation::ReadText(text(0))),
            "readDirectory" => Operation::File(FileOperation::ReadDirectory(text(0))),
            "writeTextFile" => Operation::File(FileOperation::WriteText(text(0), text(1))),
            "fail" => Operation::Fail(text(0)),
            unknown => bail!("the prelude asked for an unknown operation: {unknown}"),
        })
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
            let request = Request {
                id: id.parse().unwrap_or_default(),
                name: name.clone(),
                arguments: serde_json::from_str(json).unwrap_or_default(),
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

/// The object that `js/prelude.js` returns.
struct Prelude<'c> {
    context: &'c Context,
    object: Value<'c>,
}

impl<'c> Prelude<'c> {
    fn new(context: &'c Context) -> Result<Self> {
        let prelude = context.evaluate(include_str!("js/prelude.js"), "zut:prelude")?;
        let text = context.evaluate(include_str!("js/text.js"), "zut:text")?;
        let text = context.call(&text, &[])?;
        let write = context.function::<Write>("write");
        let exit = context.function::<Exit>("exit");
        let read = context.function::<files::ReadTextSync>("readTextFileSync");
        let request = context.function::<QueueRequest>("request");
        let object = context.call(&prelude, &[&text, &write, &exit, &read, &request])?;
        context.on_unhandled_rejection(&context.property(&object, "onUnhandledRejection")?);
        Ok(Self { context, object })
    }

    /// Runs modules that are new to this context.
    fn start(&self, modules: &[Module], entry: &Url) -> Result<(), Exception> {
        for module in modules {
            self.define(module, module.url == *entry)?;
        }
        let ids: Json = modules.iter().map(|module| module.url.as_str()).collect();
        let ids = self.context.string(&ids.to_string());
        self.call("setUp", &[&ids])?;
        self.call("run", &[&ids])?;
        Ok(())
    }

    /// Resolves an `import()`, once the module has run.
    fn finish_import(&self, id: u64, url: &Url) -> Result<(), Exception> {
        let (id, url) = (self.context.string(&id.to_string()), self.context.string(url.as_str()));
        self.call("finishImport", &[&id, &url])?;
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
        self.call("define", &[&body, &self.context.string(&details.to_string())])?;
        Ok(())
    }

    fn settle(&self, id: u64, outcome: Outcome) -> Result<(), Exception> {
        let (name, value) = match outcome {
            Ok(value) => ("resolve", value),
            Err(message) => ("reject", Json::from(message)),
        };
        let [id, name, value] = [id.to_string(), name.to_string(), value.to_string()]
            .map(|text| self.context.string(&text));
        self.call("settle", &[&id, &name, &value])?;
        Ok(())
    }

    fn call(&self, name: &str, arguments: &[&Value]) -> Result<String, Exception> {
        let function = self.context.property(&self.object, name)?;
        let value = self.context.call(&function, arguments)?;
        Ok(self.context.text(&value))
    }
}

/// Rewrites positions in a stack trace to match the original source, and drops
/// the lines that are about zut itself.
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
