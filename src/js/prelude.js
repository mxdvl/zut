// The JavaScript half of the runtime. Rust evaluates this once, calls it with
// two functions of its own, and keeps the object that comes back. Programs
// can't reach any of it except through globals and `zut:` modules.
(function (print, request) {
  "use strict";

  // Operations: ask Rust for something, and hear back through `settle`.

  const pending = new Map();
  let nextId = 1;

  const start = (name, args, callbacks) => {
    const id = nextId++;
    pending.set(id, callbacks);
    request(id, name, JSON.stringify(args));
    return id;
  };

  const promise = (name, args) => {
    // Made now rather than on failure, so that its stack shows the caller.
    const error = new Error();
    return new Promise((resolve, reject) =>
      start(name, args, {
        resolve,
        reject: (message) => reject(Object.assign(error, { message })),
      }),
    );
  };

  const settle = (id, outcome, json) => {
    const callbacks = pending.get(Number(id));
    pending.delete(Number(id));
    const value = JSON.parse(json);
    if (outcome === "resolve") callbacks?.resolve(value);
    else callbacks?.reject(value);
  };

  const fail = (error) => {
    request(0, "fail", JSON.stringify([describeError(error)]));
  };

  const describeError = (error) =>
    error instanceof Error ? `${error}\n${error.stack}` : `Uncaught ${show(error)}`;

  // Built-in modules. Each one also needs listing in `graph.rs`.

  const builtIns = {
    "zut:fs": {
      writeTextFile: (path, text) =>
        promise("writeTextFile", [String(path), String(text)]),
    },
  };

  // Modules: `define` them all, then `setUp`, then `run`.

  const modules = new Map();
  const unfinished = new Set();

  const exportsOf = (id) => builtIns[id] ?? modules.get(id).exports;

  const define = (body, json) => {
    const module = JSON.parse(json);
    modules.set(module.id, {
      ...module,
      body,
      getters: new Map(),
      exports: Object.create(null, { [Symbol.toStringTag]: { value: "Module" } }),
    });
  };

  // Runs each module as far as its `yield`: exports exist, bodies haven't run.
  // `run` must be a separate call from Rust, or async bodies would start late.
  const setUp = () => {
    for (const module of modules.values()) {
      const meta = { url: module.id, main: module.main };
      const imports = module.dependencies.map(exportsOf);
      const addExports = (getters) => {
        for (const [name, get] of Object.entries(getters)) module.getters.set(name, get);
      };
      module.steps = module.body.call(undefined, addExports, meta, ...imports);
      module.steps.next();
    }
    copyStars();
    for (const module of modules.values()) defineExports(module);
    for (const module of modules.values()) checkImports(module);
  };

  // `export * from` can lead to another `export * from`, even in a circle, so
  // keep copying names until there are no new ones.
  const copyStars = () => {
    let copied = false;
    for (const module of modules.values()) {
      for (const index of module.stars) {
        const id = module.dependencies[index];
        const names = Object.keys(builtIns[id] ?? Object.fromEntries(modules.get(id).getters));
        for (const name of names) {
          if (name === "default" || module.getters.has(name)) continue;
          module.getters.set(name, () => exportsOf(id)[name]);
          copied = true;
        }
      }
    }
    if (copied) copyStars();
  };

  const defineExports = ({ exports, getters }) => {
    for (const name of [...getters.keys()].sort()) {
      Object.defineProperty(exports, name, { get: getters.get(name), enumerable: true });
    }
    Object.preventExtensions(exports);
  };

  const checkImports = (module) => {
    for (const [index, name] of module.required) {
      const id = module.dependencies[index];
      if (!Object.hasOwn(exportsOf(id), name)) {
        throw new SyntaxError(`${id} has no export called "${name}"\n    imported by ${module.id}`);
      }
    }
  };

  // Rust defines modules in the order they should run. Each waits only for
  // imports that come before it. Nothing can wait on something later, so
  // nothing can deadlock, even when modules import each other in a circle.
  const run = () => {
    const finished = new Map();
    for (const module of modules.values()) {
      const waits = module.dependencies.map((id) => finished.get(id)).filter(Boolean);
      const result =
        waits.length > 0
          ? Promise.all(waits).then(() => execute(module))
          : execute(module);
      // Only the entry's failure is reported: it depends on everything else.
      result?.catch(() => {});
      finished.set(module.id, result);
    }
    [...finished.values()].at(-1)?.catch(fail);
  };

  const execute = (module) => {
    if (module.kind === "sync") return void module.steps.next();
    unfinished.add(module.id);
    return module.steps.next().then(() => void unfinished.delete(module.id));
  };

  // Showing values, for `console`.

  const show = (value, depth = 0, parents = []) => {
    if (typeof value === "string") return depth === 0 ? value : JSON.stringify(value);
    if (typeof value === "bigint") return `${value}n`;
    if (typeof value === "function") return `[function ${value.name || "(anonymous)"}]`;
    if (typeof value !== "object" || value === null) return String(value);
    if (value instanceof Error) return String(value);
    if (parents.includes(value)) return "[circular]";
    if (depth > 4) return "…";

    const inner = (item) => show(item, depth + 1, [...parents, value]);
    if (Array.isArray(value)) return `[${value.map(inner).join(", ")}]`;
    if (value instanceof Map) {
      const entries = [...value].map(([key, item]) => `${inner(key)} => ${inner(item)}`);
      return `Map { ${entries.join(", ")} }`;
    }
    if (value instanceof Set) return `Set { ${[...value].map(inner).join(", ")} }`;
    if (value instanceof Date) return value.toISOString();

    const name = value.constructor?.name ?? "";
    const fields = Object.entries(value).map(([key, item]) => `${key}: ${inner(item)}`);
    const body = fields.length > 0 ? `{ ${fields.join(", ")} }` : "{}";
    return name === "" || name === "Object" ? body : `${name} ${body}`;
  };

  // Globals.

  const printer =
    (stream) =>
    (...values) =>
      print(stream, values.map((value) => show(value)).join(" "));

  const globals = {
    console: {
      log: printer("stdout"),
      info: printer("stdout"),
      warn: printer("stderr"),
      error: printer("stderr"),
    },
    setTimeout: (callback, delay = 0, ...args) =>
      start("sleep", [Number(delay)], { resolve: () => callback(...args) }),
    clearTimeout: (id) => {
      if (pending.delete(id)) request(id, "cancelSleep", "[]");
    },
  };

  for (const [name, value] of Object.entries(globals)) {
    Object.defineProperty(globalThis, name, { value, writable: true, configurable: true });
  }

  return {
    define,
    setUp,
    run,
    settle,
    onUnhandledRejection: (_promise, reason) => fail(reason),
    unfinished: () => [...unfinished].join(", "),
  };
})
