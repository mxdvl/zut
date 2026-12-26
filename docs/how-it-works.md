# How Zut works

Gleam turns your code into JavaScript modules. Zut reads those modules, joins them together, and hands them to JavaScriptCore, the engine inside Safari. It then waits for any timers, and exits.

This page goes from the big picture to the details. You can stop whenever you've had enough.

## The big picture

```mermaid
flowchart TD
  gleam["Your Gleam code and packages"] -- "gleam build" --> modules["JavaScript modules"]
  modules --> graph_rs

  subgraph rust["Zut, in Rust"]
    graph_rs["graph.rs<br/>finds every module"] --> wrap["wrap.rs<br/>rewrites each one"]
    wrap --> runtime["runtime.rs<br/>starts them, then waits"]
    files["system.rs<br/>files and environment"]
  end

  subgraph engine["JavaScriptCore"]
    prelude["prelude.js<br/>modules, console, timers"] --> program["Your program"]
    program --> node["node.js<br/>node:fs and friends"]
  end

  runtime <-- "jsc.rs" --> prelude
  node <-- "jsc.rs" --> files
```

`graph.rs` and `wrap.rs` do the **loading**. The rest do the **running**. The three files in `src/js` are part of Zut, but they run inside the engine, next to your program.

| File | What it does |
| --- | --- |
| `src/main.rs` | the command line |
| `src/graph.rs` | finds every module, and the order to run them in |
| `src/wrap.rs` | turns a module into a generator function |
| `src/runtime.rs` | starts modules, then loops over timers and imports |
| `src/system.rs` | everything a program can ask of the system: files, the environment |
| `src/permissions.rs` | the `--avec-` flags |
| `src/jsc.rs` | JavaScriptCore bindings, and all the `unsafe` |
| `src/js/prelude.js` | the JavaScript half: modules, `console`, timers |
| `src/js/node.js` | the parts of Node that Gleam packages use |
| `src/js/text.js` | `TextEncoder`, `TextDecoder`, `atob` and `btoa` |

## Why JavaScriptCore

Gleam has no loops, so programs call functions instead. When a call is the last thing a function does, it's a **tail call**, and the function's own stack space is no longer needed.

```mermaid
flowchart LR
  subgraph others["Node and Deno: one frame per call"]
    direction TB
    a1["is_even(3)"] --> a2["is_odd(2)"] --> a3["is_even(1)"] --> a4["…until the stack overflows"]
  end
  subgraph jsc["JavaScriptCore: one frame, reused"]
    direction TB
    b1["is_even(3), then is_odd(2), then is_even(1)…"]
  end
  others ~~~ jsc
```

Gleam already turns a function that calls *itself* into a loop. Functions that call *each other* need the engine's help, and JavaScriptCore is the only major engine that gives it.

There are two limits. `1 + sum(n - 1)` isn't a tail call, because the addition comes afterwards. A call inside JavaScript's `try` isn't one either.

## Loading: from files to functions

JavaScriptCore's public API can run a script, but can't load a module. So Zut turns each module into a function that takes its imports as arguments.

Take this module:

```js
import { odd } from "./odd.mjs";

export function even(n) {
  return n === 0 ? true : odd(n - 1);
}
```

`wrap.rs` turns it into this, with the names shortened here:

```js
(function* ($export, $meta, $import, $0) { "use strict"; $export({ "even": () => even }); yield; ;

function even(n) {
  return n === 0 ? true : (0, $0.odd)(n - 1);
}

})
```

- **`$0`** is the first module it imports. Reading `$0.odd` on every use means it always sees the latest value.
- **`$export`** registers a function to read each export.
- **`yield`** splits the module in two, which the next section explains.
- **`(0, $0.odd)(…)`** calls `odd` by itself. Plain `$0.odd(…)` would pass `$0` as `this`.
- **Line breaks stay put**, so errors point at the right line.

The real names start with `$zut_`, because Gleam makes up names like `$1` itself.

## Running modules in order

`graph.rs` lists each module after the ones it imports. That's impossible when modules import each other in a circle, as Gleam's own standard library does:

```mermaid
flowchart LR
  app["app.mjs"] --> int["gleam/int.mjs"]
  int --> stdlib["gleam_stdlib.mjs"]
  stdlib --> bits["gleam/bit_array.mjs"]
  bits --> stdlib
```

The `yield` solves it. Zut goes through the list twice:

```mermaid
sequenceDiagram
  participant R as runtime.rs
  participant P as prelude.js
  participant M as Every module, in order
  R->>P: define each module
  R->>P: setUp
  P->>M: run as far as yield
  Note over M: Exports and functions exist.<br/>No module body has run.
  P->>P: check that every import exists
  R->>P: run
  P->>M: run the rest
  Note over M: Bodies run, one after another.
```

By the time any body runs, every function in every module already exists.

A module that uses top-level `await` becomes an `async function*`. Modules wait only for imports that come **before them in the list**. Nothing waits for something later, so nothing can deadlock.

## Waiting: the event loop

Once the modules have run, `runtime.rs` loops until there's nothing left to wait for.

```mermaid
flowchart TD
  start(["Modules have run"]) --> requests["Deal with requests:<br/>start timers, load imports"]
  requests --> timers{"Any timers left?"}
  timers -- "yes" --> sleep["Sleep until the next one,<br/>then call back"]
  sleep --> requests
  timers -- "no" --> done(["Exit"])
```

An uncaught error is a request too. It ends the loop, and Zut prints the error and exits with 1.

Promise callbacks don't appear here, because JavaScriptCore runs them itself each time Rust calls into it.

If the loop ends while a top-level `await` is still waiting, nothing can ever wake it, so Zut reports an error.

## Talking to the engine

Values cross between Rust and JavaScript in `jsc.rs`, almost always as strings of JSON. That's slower than sharing objects, but there's very little to understand.

There are two kinds of call. **Files block**: JavaScript waits for the answer.

```mermaid
sequenceDiagram
  participant G as Your Gleam code
  participant S as simplifile
  participant N as node.js
  participant F as system.rs
  G->>S: simplifile.read("poem.txt")
  S->>N: fs.readFileSync("poem.txt")
  N->>F: system("read", ["poem.txt"])
  alt --avec-fs was given
    F-->>N: the contents
    N-->>S: bytes
    S-->>G: Ok("…")
  else it wasn't
    F-->>N: EACCES
    N-->>S: throws an error
    S-->>G: Error(Eacces)
  end
```

**Timers and `import()` don't block**: JavaScript leaves a request with a number, and Rust calls back with that number later.

```mermaid
sequenceDiagram
  participant J as Your code
  participant P as prelude.js
  participant R as runtime.rs
  J->>P: setTimeout(callback, 100)
  P->>R: request 7: sleep for 100 ms
  Note over J: carries on, and finishes
  Note over R: sleeps
  R->>P: wake 7
  P->>J: callback()
```

Every request to the system goes through `SystemRequest` in `src/system.rs`, which checks permissions first. Apart from printing and loading modules, JavaScript has no other way out, so there's only one place to get right.

## Types

Zut's own JavaScript has JSDoc types, checked by TypeScript at its strictest. Nothing is compiled: the files in `src/js` run exactly as you read them.

The types matter most where Rust and JavaScript meet, because no compiler sees both sides. Two lists in `src/js` describe that boundary:

- **`SystemResults`** in `node.js`: each operation, and what it gives back. Its other half is `run` in `src/system.rs`.
- **`Requests`** in `prelude.js`: each request, and its arguments. Its other half is `Action::parse` in `src/runtime.rs`.

If you change one half, change the other. The checker trusts that the two agree.

## Changing things

| To… | Look at |
| --- | --- |
| add a Node function that a package needs | `src/js/node.js`. If it touches the disk, `src/system.rs` and `SystemResults` too |
| add a new `node:` module | `src/js/node.js`, and `BUILT_INS` in `src/graph.rs` |
| add a global | `globals` in `src/js/prelude.js` |
| add a permission | `src/permissions.rs`, and `check_permission` in `src/system.rs` |
| support a new kind of request | `Action` in `src/runtime.rs`, and `Requests` in `src/js/prelude.js` |
| change how imports are rewritten | `src/wrap.rs`, then run every test |

`mise run check` lints, checks types and tests Zut. `mise run gleam` runs the Gleam example and its tests.
