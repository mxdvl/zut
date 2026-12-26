// The JavaScript half of the runtime. Rust evaluates this once, calls it with
// a few functions of its own, and keeps the object that comes back. Programs
// can't reach any of it except through globals.

/**
 * Everything Rust can be asked for, with the arguments each one takes.
 * `Action::parse` in `runtime.rs` is the other half.
 *
 * @typedef {object} Requests
 * @property {[milliseconds: number]} sleep
 * @property {[]} cancelSleep
 * @property {[specifier: string, importer: string]} import
 * @property {[message: string]} fail
 */

/**
 * What to do when Rust answers. A timer has `wake`, and an import the rest.
 *
 * @typedef {object} Callbacks
 * @property {() => void} [wake]
 * @property {(exports: Exports) => void} [resolve]
 * @property {(error: unknown) => void} [reject]
 * @property {(message: string) => void} [refuse]
 */

/**
 * What `runtime.rs` says about a module.
 *
 * @typedef {object} Details
 * @property {string} id - its URL
 * @property {boolean} main
 * @property {string[]} dependencies
 * @property {[dependency: number, name: string][]} required
 * @property {number[]} stars - indices of the dependencies in `export * from`
 */

/** @typedef {() => unknown} Getter */

/** @typedef {Generator<void, void> | AsyncGenerator<void, void>} Steps */

/**
 * The function that `wrap.rs` makes.
 *
 * @typedef {(
 *   addExports: (getters: Record<string, Getter>) => void,
 *   meta: { url: string, main: boolean },
 *   importModule: (specifier: string) => Promise<Exports>,
 *   ...imports: Exports[]
 * ) => Steps} Body
 */

/**
 * @typedef {Details & {
 *   body: Body,
 *   getters: Map<string, Getter>,
 *   exports: Exports,
 *   steps?: Steps,
 * }} Module
 */

(/**
 * @param {Text} text
 * @param {Record<string, Exports>} builtIns
 * @param {Write} write
 * @param {(id: number, name: keyof Requests, json: string) => void} request
 */
function (text, builtIns, write, request) {
  "use strict";

  // Requests: ask Rust for something, and get called back with the same id.

  /** @type {Map<number, Callbacks>} */
  const pending = new Map();
  let nextId = 1;

  /**
   * @template {keyof Requests} Name
   * @param {Name} name
   * @param {Requests[Name]} args
   * @param {Callbacks} callbacks
   */
  const start = (name, args, callbacks) => {
    const id = nextId++;
    pending.set(id, callbacks);
    request(id, name, JSON.stringify(args));
    return id;
  };

  // Rust sends every number as text.
  const finish = (/** @type {string} */ id) => {
    const callbacks = pending.get(Number(id));
    pending.delete(Number(id));
    return callbacks ?? {};
  };

  const fail = (/** @type {unknown} */ error) => {
    request(0, "fail", JSON.stringify([describeError(error)]));
  };

  const describeError = (/** @type {unknown} */ error) =>
    error instanceof Error ? `${error}\n${error.stack}` : `Uncaught ${show(error)}`;

  // Modules: `define` them all, then `setUp`, then `run`.

  /** @type {Map<string, Module>} */
  const modules = new Map();
  /**
   * The promise each module that has started will settle, if it had to wait.
   *
   * @type {Map<string, Promise<unknown> | undefined>}
   */
  const finished = new Map();
  /** @type {Set<string>} */
  const unfinished = new Set();

  const moduleCalled = (/** @type {string} */ id) => {
    const module = modules.get(id);
    if (module === undefined) throw new Error(`Rust never defined ${id}`);
    return module;
  };

  const exportsOf = (/** @type {string} */ id) => builtIns[id] ?? moduleCalled(id).exports;

  /** @returns {Module[]} */
  const modulesIn = (/** @type {string} */ json) => JSON.parse(json).map(moduleCalled);

  /**
   * @param {Body} body
   * @param {string} json
   */
  const define = (body, json) => {
    /** @type {Details} */
    const details = JSON.parse(json);
    modules.set(details.id, {
      ...details,
      body,
      getters: new Map(),
      exports: Object.create(null, { [Symbol.toStringTag]: { value: "Module" } }),
    });
  };

  // Runs each module as far as its `yield`: exports exist, bodies haven't run.
  // `run` must be a separate call from Rust, or async bodies would start late.
  const setUp = (/** @type {string} */ ids) => {
    const batch = modulesIn(ids);
    for (const module of batch) {
      const meta = { url: module.id, main: module.main };
      const imports = module.dependencies.map(exportsOf);
      const addExports = (/** @type {Record<string, Getter>} */ getters) => {
        for (const [name, get] of Object.entries(getters)) module.getters.set(name, get);
      };
      module.steps = module.body.call(undefined, addExports, meta, importFrom(module.id), ...imports);
      module.steps.next();
    }
    copyStars(batch);
    batch.forEach(defineExports);
    batch.forEach(checkImports);
  };

  // `export * from` can lead to another `export * from`, even in a circle, so
  // keep copying names until there are no new ones.
  const copyStars = (/** @type {Module[]} */ batch) => {
    let copied = false;
    for (const module of batch) {
      for (const index of module.stars) {
        const id = dependencyOf(module, index);
        const builtIn = builtIns[id];
        const names = builtIn ? Object.keys(builtIn) : [...moduleCalled(id).getters.keys()];
        for (const name of names) {
          if (name === "default" || module.getters.has(name)) continue;
          module.getters.set(name, () => exportsOf(id)[name]);
          copied = true;
        }
      }
    }
    if (copied) copyStars(batch);
  };

  const defineExports = (/** @type {Module} */ { exports, getters }) => {
    const inOrder = [...getters].sort(([first], [second]) => (first < second ? -1 : 1));
    for (const [name, get] of inOrder) {
      Object.defineProperty(exports, name, { get, enumerable: true });
    }
    Object.preventExtensions(exports);
  };

  /**
   * @param {Module} module
   * @param {number} index
   */
  const dependencyOf = (module, index) => {
    const id = module.dependencies[index];
    if (id === undefined) throw new Error(`${module.id} has no dependency ${index}`);
    return id;
  };

  const checkImports = (/** @type {Module} */ module) => {
    for (const [index, name] of module.required) {
      const id = dependencyOf(module, index);
      if (!Object.hasOwn(exportsOf(id), name)) {
        throw new SyntaxError(`${id} has no export called "${name}"\n    imported by ${module.id}`);
      }
    }
  };

  // Rust defines modules in the order they should run. Each waits only for
  // imports that come before it. Nothing can wait on something later, so
  // nothing can deadlock, even when modules import each other in a circle.
  const run = (/** @type {string} */ ids) => {
    /** @type {Promise<never> | undefined} */
    let failure;
    for (const module of modulesIn(ids)) {
      try {
        finished.set(module.id, failure ?? startModule(module));
      } catch (error) {
        // A module that throws takes the rest of its batch with it.
        failure = Promise.reject(error);
        finished.set(module.id, failure);
      }
      // Whoever asked for the batch hears about failures, through its last module.
      finished.get(module.id)?.catch(() => {});
    }
  };

  /** @returns {Promise<unknown> | undefined} */
  const startModule = (/** @type {Module} */ module) => {
    const waits = module.dependencies.map((id) => finished.get(id)).filter((it) => it !== undefined);
    return waits.length > 0 ? Promise.all(waits).then(() => execute(module)) : execute(module);
  };

  /** @returns {Promise<unknown> | undefined} */
  const execute = (/** @type {Module} */ { id, steps }) => {
    const result = steps?.next();
    // Only an async module gives a promise.
    if (!(result instanceof Promise)) return undefined;
    unfinished.add(id);
    return result.finally(() => unfinished.delete(id));
  };

  // `import()`: Rust loads and starts the module, then calls one of these.

  /** @returns {(specifier: string) => Promise<Exports>} */
  const importFrom = (/** @type {string} */ importer) => (specifier) => {
    // Made now rather than on failure, so that its stack shows the caller.
    const error = new Error();
    return new Promise((resolve, reject) =>
      start("import", [String(specifier), importer], {
        resolve,
        reject,
        refuse: (message) => reject(Object.assign(error, { message })),
      }),
    );
  };

  /**
   * @param {string} id
   * @param {string} url
   */
  const finishImport = (id, url) => {
    const { resolve, reject } = finish(id);
    Promise.resolve(finished.get(url)).then(() => resolve?.(exportsOf(url)), reject);
  };

  /**
   * @param {string} id
   * @param {string} message
   */
  const refuseImport = (id, message) => finish(id).refuse?.(message);

  // Showing values, for `console`.

  /**
   * @param {unknown} value
   * @param {number} depth
   * @param {object[]} parents
   * @returns {string}
   */
  const show = (value, depth = 0, parents = []) => {
    if (typeof value === "string") return depth === 0 ? value : JSON.stringify(value);
    if (typeof value === "bigint") return `${value}n`;
    if (typeof value === "function") return `[function ${value.name || "(anonymous)"}]`;
    if (typeof value !== "object" || value === null) return String(value);
    if (value instanceof Error) return String(value);
    if (parents.includes(value)) return "[circular]";
    if (depth > 4) return "…";

    const inner = (/** @type {unknown} */ item) => show(item, depth + 1, [...parents, value]);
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

  /** @returns {(...values: unknown[]) => void} */
  const printer =
    (/** @type {"stdout" | "stderr"} */ stream) =>
    (...values) =>
      write(stream, `${values.map((value) => show(value)).join(" ")}\n`);

  const globals = {
    ...text,
    console: {
      log: printer("stdout"),
      info: printer("stdout"),
      warn: printer("stderr"),
      error: printer("stderr"),
    },
    process: builtIns["node:process"]?.["default"],
    /**
     * @param {(...args: unknown[]) => void} callback
     * @param {number} delay
     * @param {unknown[]} args
     */
    setTimeout: (callback, delay = 0, ...args) =>
      start("sleep", [Number(delay)], { wake: () => callback(...args) }),
    clearTimeout: (/** @type {number} */ id) => {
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
    watch: (/** @type {string} */ id) => void finished.get(id)?.catch(fail),
    wake: (/** @type {string} */ id) => finish(id).wake?.(),
    finishImport,
    refuseImport,
    /**
     * @param {Promise<unknown>} _promise
     * @param {unknown} reason
     */
    onUnhandledRejection: (_promise, reason) => fail(reason),
    unfinished: () => [...unfinished].join(", "),
  };
})
