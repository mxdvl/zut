# Zut

*Last alphabetically.*

A small JavaScript runtime for Gleam, written in Rust on JavaScriptCore. Inspired by [avril](https://avril.land/) and Deno 1, with proper tail calls and Gleam in mind.

```sh
mise install
mise run zut -- run --allow-write examples/hello.js
```

[mise](https://mise.jdx.dev/) installs Rust and Gleam, but not JavaScriptCore. On Debian and Ubuntu, get it with `apt install libjavascriptcoregtk-4.1-dev`. On macOS it links the system framework, which hasn't been tested yet.

## The idea

Recursion is how Gleam programs loop, but most JavaScript engines overflow the stack when functions call each other too many times. JavaScriptCore doesn't, so Zut runs Gleam's JavaScript on it.

Ordinary Gleam packages, such as `simplifile`, work unchanged. Zut has no API of its own to learn: it provides the parts of Node that those packages call, and nothing more.

## Gleam

`mise run gleam` builds `examples/gleam`, then runs it and its tests on Zut.

`gleam test` can only start Node, Deno or Bun, so `examples/gleam/test.js` starts the tests instead. They use Gleam's own runner, `gleeunit`. The test suites of Gleam's standard library and of `simplifile` both pass this way.

## What works

- `.js` and `.mjs` files, with relative imports, `import()`, import cycles and top-level await
- tail calls that don't grow the stack, across modules too
- `node:fs`, `node:fs/promises`, `node:path` and `node:process`, as far as Gleam packages need
- `console`, `process`, `setTimeout`, `clearTimeout`, `TextEncoder`, `TextDecoder`, `atob` and `btoa`
- uncaught errors that point at the right line

Files are off limits without `--allow-read` or `--allow-write`. Programs see the same `EACCES` error that the system would give. Loading modules never needs a flag.

## What doesn't

- anything in Node or on the web that no Gleam package has needed yet
- packages from npm or URLs
- TypeScript
- Windows

`gleam_json` can't name the unexpected byte in invalid JSON, because JavaScriptCore's error messages don't. Bun has the same limit.

Lines in `error.stack` are always right, but columns can be off, because Zut rewrites imports.

## Reading the code

| File | What it does |
| --- | --- |
| `src/main.rs` | the command line |
| `src/graph.rs` | finds every module, and the order to run them in |
| `src/wrap.rs` | turns a module into a generator function |
| `src/runtime.rs` | starts modules, then loops over timers and imports |
| `src/files.rs` | file operations, and the permission to do them |
| `src/js/prelude.js` | the JavaScript half: modules, `console`, timers |
| `src/js/node.js` | the parts of Node that Gleam packages use |
| `src/js/text.js` | `TextEncoder`, `TextDecoder`, `atob` and `btoa` |
| `src/jsc.rs` | JavaScriptCore bindings, and all the `unsafe` |

JavaScriptCore's public API can't load ES modules, so Zut links them itself. Each module becomes a generator with one `yield`: everything before it sets up the exports, everything after it is the module's body. `src/wrap.rs` has an example.

A call is only a tail call in strict mode, which modules always are, and never inside `try` or after `await`.

## Tests

`mise run check` lints and tests.

## Licence

[MIT](LICENSE)
