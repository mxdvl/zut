//! Runs a list of modules, then keeps going until there is nothing to wait for.

use crate::{
    graph::Module,
    jsc::{Context, Exception, Native, Value},
    wrap::Kind,
};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value as Json, json};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    time::Duration,
};
use tokio::{fs, task::JoinSet, time::Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Permission {
    Allowed,
    Denied,
}

#[derive(Clone, Copy)]
pub struct Options {
    pub write: Permission,
}

pub fn run(modules: &[Module], options: Options) -> Result<()> {
    let context = Context::new();
    let outcome = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(execute(&context, modules, options));

    outcome.map_err(|error| anyhow!(locate(&format!("{error:#}"), modules)))
}

async fn execute(context: &Context, modules: &[Module], options: Options) -> Result<()> {
    let prelude = Prelude::new(context)?;

    for (index, module) in modules.iter().enumerate() {
        let is_entry = index + 1 == modules.len();
        prelude.define(module, is_entry)?;
    }
    prelude.call("setUp", &[])?;
    prelude.call("run", &[])?;

    wait(&prelude, options).await?;

    match prelude.call("unfinished", &[])?.as_str() {
        "" => Ok(()),
        stuck => bail!("nothing left to do, but a top-level await is still waiting in {stuck}"),
    }
}

/// The event loop.
async fn wait(prelude: &Prelude<'_>, options: Options) -> Result<()> {
    let mut timers: BTreeSet<(Instant, u64)> = BTreeSet::new();
    let mut jobs: JoinSet<(u64, Outcome)> = JoinSet::new();

    loop {
        for request in take_requests() {
            let id = request.id;
            match request.operation()? {
                Operation::Sleep(delay) => {
                    timers.insert((Instant::now() + delay, id));
                }
                Operation::CancelSleep => timers.retain(|(_, timer)| *timer != id),
                Operation::WriteTextFile { path, text } => {
                    jobs.spawn(async move { (id, write_text_file(path, text, options).await) });
                }
                Operation::Fail(message) => bail!(message),
            }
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

/// What an operation sends back: a value, or the message of an `Error`.
type Outcome = std::result::Result<Json, String>;

async fn write_text_file(path: String, text: String, options: Options) -> Outcome {
    if options.write == Permission::Denied {
        return Err(format!("writing to {path} needs --allow-write"));
    }
    match fs::write(&path, text).await {
        Ok(()) => Ok(Json::Null),
        Err(error) => Err(format!("can't write to {path}: {error}")),
    }
}

enum Operation {
    Sleep(Duration),
    CancelSleep,
    WriteTextFile { path: String, text: String },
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
            "writeTextFile" => Operation::WriteTextFile { path: text(0), text: text(1) },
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
    fn call(arguments: Vec<String>) {
        if let [id, name, json] = arguments.as_slice() {
            let request = Request {
                id: id.parse().unwrap_or_default(),
                name: name.clone(),
                arguments: serde_json::from_str(json).unwrap_or_default(),
            };
            REQUESTS.with_borrow_mut(|requests| requests.push(request));
        }
    }
}

struct Print;

impl Native for Print {
    fn call(arguments: Vec<String>) {
        use std::io::Write;

        // Like Node, carry on if the reader has gone away (`zut run … | head`).
        let _ = match arguments.as_slice() {
            [stream, text] if stream == "stderr" => writeln!(std::io::stderr(), "{text}"),
            [_, text] => writeln!(std::io::stdout(), "{text}"),
            _ => Ok(()),
        };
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
        let print = context.function::<Print>("print");
        let request = context.function::<QueueRequest>("request");
        let object = context.call(&prelude, &[&print, &request])?;
        context.on_unhandled_rejection(&context.property(&object, "onUnhandledRejection")?);
        Ok(Self { context, object })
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
        .filter(|line| !line.contains("zut:prelude") && !line.ends_with("[native code]"))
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
