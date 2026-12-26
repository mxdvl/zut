//! Runs a program, then keeps going until there is nothing to wait for.

use crate::{
    graph::{self, Module},
    jsc::{Context, Exception, Native, Value},
    system::SystemRequest,
};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value as Json, json};
use std::{
    cell::RefCell,
    collections::{BTreeSet, VecDeque},
    env,
    io::Write as _,
    thread,
    time::{Duration, Instant},
};
use url::Url;

/// `arguments` are the program's own, for `process.argv`.
pub fn run(file: &str, arguments: &[String]) -> Result<()> {
    let context = Context::new();
    execute(&context, file, arguments).map_err(|error| anyhow!(tidy(&format!("{error:#}"))))
}

fn execute(context: &Context, file: &str, arguments: &[String]) -> Result<()> {
    let entry = graph::entry(file)?;
    let prelude = Prelude::new(context, &argv(&entry, arguments)?)?;

    let mut modules = graph::load(&entry, &[])?;
    prelude.start(&modules, &entry)?;
    prelude.call("watch", &[entry.as_str()])?;

    wait(&prelude, &entry, &mut modules)?;

    match prelude.call("unfinished", &[])?.as_str() {
        "" => Ok(()),
        stuck => bail!("nothing left to do, but a top-level await is still waiting in {stuck}"),
    }
}

/// What Node calls `process.argv`: the runtime, the program, then its arguments.
fn argv(entry: &Url, arguments: &[String]) -> Result<Vec<String>> {
    let program = entry.to_file_path().expect("the entry is a file");
    let paths = [env::current_exe()?, program].map(|path| path.to_string_lossy().into_owned());
    Ok([&paths, arguments].concat())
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

/// The object that `js/prelude.js` returns.
struct Prelude<'c> {
    context: &'c Context,
    object: Value<'c>,
}

impl<'c> Prelude<'c> {
    fn new(context: &'c Context, argv: &[String]) -> Result<Self> {
        let run = |script: &str, name: &str, arguments: &[&Value<'c>]| {
            let function = context.evaluate(script, name)?;
            context.call(&function, arguments)
        };
        let write = context.function::<Write>("write");
        let exit = context.function::<Exit>("exit");
        let system = context.function::<SystemRequest>("system");
        let argv = context.string(&Json::from(argv).to_string());
        let request = context.function::<QueueRequest>("request");

        let text = run(include_str!("js/text.js"), "zut:text", &[])?;
        let node =
            run(include_str!("js/node.js"), "zut:node", &[&text, &system, &write, &exit, &argv])?;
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

/// Tidies a stack trace, and drops the lines that are about Zut itself.
fn tidy(error: &str) -> String {
    error
        .lines()
        .filter(|line| !line.contains("@zut:") && !line.starts_with("zut:"))
        .filter(|line| !line.is_empty() && !line.ends_with("[native code]"))
        .map(|line| tidy_frame(line).unwrap_or_else(|| line.to_string()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `even@file:///even.js:3:9` becomes `    at even (file:///even.js:3)`.
///
/// The column goes because it counts what `wrap` added. Lines are always right.
fn tidy_frame(frame: &str) -> Option<String> {
    let start = frame.find("file:///")?;
    let (position, column) = frame[start..].rsplit_once(':')?;
    let _: u32 = column.parse().ok()?;

    Some(match frame[..start].trim_end_matches('@') {
        "" => format!("    at {position}"),
        function => format!("    at {function} ({position})"),
    })
}
