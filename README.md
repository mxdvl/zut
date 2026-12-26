# zut

*Last alphabetically.*

A small JavaScript and TypeScript runtime, written in Rust on JavaScriptCore. Inspired by [avril](https://avril.land/) and Deno 1, with proper tail calls and Gleam in mind.

```sh
mise install
mise run zut -- run --allow-write examples/hello.ts
```

[mise](https://mise.jdx.dev/) installs Rust and Gleam, but not JavaScriptCore. On Debian and Ubuntu, get it with `apt install libjavascriptcoregtk-4.1-dev`. On macOS it links the system framework, which hasn't been tested yet.

## What works

- `.ts`, `.mts`, `.js` and `.mjs` files, with relative imports
- top-level await, import cycles and live bindings
- tail calls that don't grow the stack, across modules too
- `console`, `setTimeout` and `clearTimeout`
- `writeTextFile` from `zut:fs`, only with `--allow-write`
- uncaught errors that point at the original TypeScript

## What doesn't, yet

- `import()`, `fetch`, `URL`, streams and the rest of ECMA-429
- packages: npm, JSR, URLs and import maps
- type checking: types are removed, not checked
- `error.stack` read by a program shows positions in the generated code
- `node:` modules, on purpose. Gleam's `gleeunit` needs `node:fs`, so `gleam test` can't use zut.

## Gleam

`mise run gleam` builds `examples/gleam` and runs it on zut.

## Reading the code

| File | What it does |
| --- | --- |
| `src/main.rs` | the command line |
| `src/graph.rs` | finds every module, and the order to run them in |
| `src/strip.rs` | TypeScript to JavaScript, with a source map |
| `src/wrap.rs` | turns a module into a generator function |
| `src/runtime.rs` | sets modules up, runs them, then loops over timers and files |
| `src/js/prelude.js` | the JavaScript half: modules, `console`, timers |
| `src/jsc.rs` | JavaScriptCore bindings, and all the `unsafe` |

JavaScriptCore's public API can't load ES modules, so zut links them itself. Each module becomes a generator with one `yield`: everything before it sets up the exports, everything after it is the module's body. `src/wrap.rs` has an example.

A call is only a tail call in strict mode, which modules always are, and never inside `try` or after `await`.

## Tests

`mise run check` lints and tests.

## Licence

[MIT](LICENSE)
