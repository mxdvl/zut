# Zut

*Last alphabetically.*

A small JavaScript runtime for Gleam, written in Rust on JavaScriptCore. Inspired by [avril](https://avril.land/) and Deno 1, with proper tail calls and Gleam in mind.

```sh
mise install
mise run zut -- run --avec-fs examples/hello.js
```

[mise](https://mise.jdx.dev/) installs the tools, but not JavaScriptCore. On Debian and Ubuntu, get it with `apt install libjavascriptcoregtk-4.1-dev`. macOS already has it.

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

## Permissions

A program can't reach the outside world unless you say so:

| Flag | What it gives |
| --- | --- |
| `--avec-fs` | files, and the working directory |
| `--avec-env` | environment variables |
| `--avec-tout` | everything |

```sh
zut run --avec-fs main.js --name Zut
```

Flags for Zut go before the file. Everything after it goes to the program, and never needs a flag, because you typed it yourself. Printing and loading modules don't need one either.

Without `--avec-fs`, programs see the same `EACCES` error that the system would give. Without `--avec-env`, reading any variable is an error, so a missing flag is never mistaken for a missing variable.

There is no `--avec-net` yet, because Zut has no network access to allow.

## What doesn't

- anything in Node or on the web that no Gleam package has needed yet
- packages from npm or URLs
- TypeScript
- Windows

`gleam_json` can't name the unexpected byte in invalid JSON, because JavaScriptCore's error messages don't. Bun has the same limit.

Lines in `error.stack` are always right, but columns can be off, because Zut rewrites imports.

## How it works

[How Zut works](docs/how-it-works.md) explains how the parts fit together, with diagrams, and which file to change for what.

## Tests

`mise run check` lints, checks types and tests.

## Licence

[MIT](LICENSE)
