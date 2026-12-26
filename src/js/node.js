// The parts of Node that Gleam packages use, and no more. When one needs
// something new, add it here, and list any new module in `graph.rs`.
//
// An option that isn't supported throws, rather than being quietly ignored.

/**
 * Every operation in `system.rs`, and what it gives back.
 *
 * @typedef {object} SystemResults
 * @property {Record<string, string>} environment
 * @property {string} workingDirectory
 * @property {string} read
 * @property {string[]} readDirectory
 * @property {StatsFields} stat
 * @property {StatsFields} lstat
 * @property {null} write
 * @property {null} append
 * @property {null} makeDirectory
 * @property {null} makeDirectories
 * @property {null} remove
 * @property {null} removeAll
 * @property {null} rename
 * @property {null} copy
 * @property {null} link
 * @property {null} symlink
 * @property {null} changeMode
 * @property {null} changeTimes
 */

/** @typedef {Record<"dev" | "ino" | "mode" | "nlink" | "uid" | "gid" | "size" | "atimeMs" | "mtimeMs" | "ctimeMs", number>} StatsFields */

/** @typedef {(stream: "stdout" | "stderr", text: string) => void} Write */

/** @typedef {Record<string, unknown>} Exports */

(/**
 * @param {Text} text
 * @param {(operation: keyof SystemResults, json: string) => string} system
 * @param {Write} write
 * @param {(code: number) => never} exit
 * @param {string} argv - as JSON
 */
function (text, system, write, exit, argv) {
  "use strict";

  const { TextEncoder, TextDecoder } = text;

  /** @type {(path: unknown) => asserts path is string} */
  const checkPath = (path) => {
    if (typeof path === "string") return;
    const error = new TypeError(`A path must be a string, not ${typeof path}`);
    throw Object.assign(error, { code: "ERR_INVALID_ARG_TYPE" });
  };

  /**
   * Asks Rust, which checks permissions first.
   *
   * @template {keyof SystemResults} Operation
   * @param {Operation} operation
   * @param {(string | number)[]} args
   * @returns {SystemResults[Operation]}
   */
  const ask = (operation, ...args) => {
    const { value, code, message } = JSON.parse(system(operation, JSON.stringify(args)));
    if (code !== undefined) throw Object.assign(new Error(message), { code });
    return value;
  };

  // node:fs

  /**
   * @template {keyof SystemResults} Operation
   * @param {Operation} operation
   * @param {string} path
   * @param {(string | number)[]} rest
   */
  const run = (operation, path, ...rest) => {
    checkPath(path);
    return ask(operation, path, ...rest);
  };

  /**
   * @param {object} options
   * @param {string[]} allowed
   */
  const allowOnly = (options, ...allowed) => {
    const unknown = Object.keys(options).find((name) => !allowed.includes(name));
    if (unknown !== undefined) throw new Error(`Zut doesn't support the option "${unknown}" yet`);
  };

  // What reading a file gives: bytes that can turn themselves into text.
  class Buffer extends Uint8Array {
    /** @override */
    toString() {
      return new TextDecoder().decode(this);
    }
  }

  /** @param {Uint8Array} bytes */
  const bytesToBinary = (bytes) => {
    const size = 8192;
    const chunks = Array.from({ length: Math.ceil(bytes.length / size) }, (_, index) =>
      String.fromCharCode(...bytes.subarray(index * size, (index + 1) * size)),
    );
    return chunks.join("");
  };

  /** @param {string | Uint8Array} data */
  const toBinary = (data) =>
    bytesToBinary(typeof data === "string" ? new TextEncoder().encode(data) : data);

  /**
   * @param {string} path
   * @param {string | { encoding?: string | null }} options
   */
  const readFileSync = (path, options = {}) => {
    const { encoding, ...rest } = typeof options === "string" ? { encoding: options } : options;
    allowOnly(rest);
    if (encoding && !["utf8", "utf-8"].includes(encoding)) {
      throw new Error(`Zut doesn't support the encoding "${encoding}" yet`);
    }
    const binary = run("read", path);
    const buffer = new Buffer(Array.from(binary, (character) => character.charCodeAt(0)));
    return encoding ? buffer.toString() : buffer;
  };

  /** @type {(path: string, data: string | Uint8Array) => void} */
  const writeFileSync = (path, data) => void run("write", path, toBinary(data));
  /** @type {(path: string, data: string | Uint8Array) => void} */
  const appendFileSync = (path, data) => void run("append", path, toBinary(data));

  /**
   * @param {string} path
   * @param {object} options
   */
  const readdirSync = (path, options = {}) => {
    allowOnly(options);
    return run("readDirectory", path);
  };

  /**
   * @param {string} path
   * @param {{ recursive?: boolean }} options
   */
  const mkdirSync = (path, options = {}) => {
    allowOnly(options, "recursive");
    run(options.recursive ? "makeDirectories" : "makeDirectory", path);
  };

  /**
   * @param {string} path
   * @param {{ recursive?: boolean }} options
   */
  const rmSync = (path, options = {}) => {
    allowOnly(options, "recursive");
    run(options.recursive ? "removeAll" : "remove", path);
  };

  const unlinkSync = (/** @type {string} */ path) => void run("remove", path);
  /** @typedef {(from: string, to: string) => void} FromTo */

  /** @type {FromTo} */
  const renameSync = (from, to) => void run("rename", from, to);
  /** @type {FromTo} */
  const copyFileSync = (from, to) => void run("copy", from, to);
  /** @type {FromTo} */
  const linkSync = (target, path) => void run("link", target, path);
  /** @type {FromTo} */
  const symlinkSync = (target, path) => void run("symlink", target, path);
  /** @type {(path: string, mode: number) => void} */
  const chmodSync = (path, mode) => void run("changeMode", path, mode);

  /**
   * Node counts plain numbers in seconds, and dates in milliseconds.
   *
   * @param {number | Date} time
   */
  const milliseconds = (time) => (time instanceof Date ? time.getTime() : Number(time) * 1000);
  /** @type {(path: string, accessed: number | Date, modified: number | Date) => void} */
  const utimesSync = (path, accessed, modified) =>
    void run("changeTimes", path, milliseconds(accessed), milliseconds(modified));

  /** @param {StatsFields} fields */
  const toStats = (fields) => {
    // The part of `mode` that says what kind of thing it is.
    const kind = fields.mode & 0o170000;
    return {
      ...fields,
      isFile: () => kind === 0o100000,
      isDirectory: () => kind === 0o040000,
      isSymbolicLink: () => kind === 0o120000,
    };
  };

  const statSync = (/** @type {string} */ path) => toStats(run("stat", path));
  const lstatSync = (/** @type {string} */ path) => toStats(run("lstat", path));

  // node:path, for Linux and macOS

  /** @param {string} path */
  const normalize = (path) => {
    checkPath(path);
    const isAbsolute = path.startsWith("/");
    const parts = path.split("/").reduce((/** @type {string[]} */ kept, part) => {
      if (part === "" || part === ".") return kept;
      if (part !== "..") return [...kept, part];
      if (kept.length > 0 && kept.at(-1) !== "..") return kept.slice(0, -1);
      return isAbsolute ? kept : [...kept, ".."];
    }, []);

    const end = path.endsWith("/") && parts.length > 0 ? "/" : "";
    const joined = parts.join("/") + end;
    return isAbsolute ? `/${joined}` : joined || (path.endsWith("/") ? "./" : ".");
  };

  /** @param {string[]} paths */
  const resolve = (...paths) => {
    for (const path of paths) checkPath(path);
    const isAbsolute = paths.some((path) => path.startsWith("/"));
    const start = isAbsolute ? "/" : ask("workingDirectory");
    const full = paths.reduce(
      (base, path) => (path.startsWith("/") ? path : `${base}/${path}`),
      start,
    );
    return normalize(full).replace(/(.)\/$/, "$1");
  };

  // node:process, which is also a global

  /** @type {Record<string, string> | undefined} */
  let environment;

  const process = {
    /** @type {string[]} */
    argv: JSON.parse(argv),
    // Changes stay inside the program.
    get env() {
      environment ??= ask("environment");
      return environment;
    },
    cwd: () => ask("workingDirectory"),
    exit: (code = 0) => void exit(code),
    stdout: { write: (/** @type {string} */ text) => void write("stdout", text) },
    stderr: { write: (/** @type {string} */ text) => void write("stderr", text) },
  };

  /**
   * `import fs from "node:fs"` and `import { statSync } from "node:fs"` both work.
   * Getters are kept, so that `env` is only read when a program wants it.
   *
   * @template {object} Names
   * @param {Names} names
   */
  const withDefault = (names) =>
    Object.defineProperties({ default: names }, Object.getOwnPropertyDescriptors(names));

  /** @type {Record<string, Exports>} */
  const modules = {
    "node:fs": withDefault({
      appendFileSync,
      chmodSync,
      copyFileSync,
      linkSync,
      lstatSync,
      mkdirSync,
      readFileSync,
      readdirSync,
      renameSync,
      rmSync,
      statSync,
      symlinkSync,
      unlinkSync,
      utimesSync,
      writeFileSync,
    }),
    // These block too: they only have to look like promises.
    "node:fs/promises": withDefault({
      /** @param {Parameters<typeof readFileSync>} args */
      readFile: async (...args) => readFileSync(...args),
      /** @param {Parameters<typeof readdirSync>} args */
      readdir: async (...args) => readdirSync(...args),
    }),
    "node:path": withDefault({ normalize, resolve }),
    "node:process": withDefault(process),
  };
  return modules;
})
