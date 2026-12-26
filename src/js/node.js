// The parts of Node that Gleam packages use, and no more. When one needs
// something new, add it here, and list any new module in `graph.rs`.
//
// An option that isn't supported throws, rather than being quietly ignored.
(function (text, file, write, exit, workingDirectory) {
  "use strict";

  const { TextEncoder, TextDecoder } = text;

  const checkPath = (path) => {
    if (typeof path === "string") return;
    const error = new TypeError(`A path must be a string, not ${typeof path}`);
    throw Object.assign(error, { code: "ERR_INVALID_ARG_TYPE" });
  };

  // node:fs

  const run = (operation, path, ...rest) => {
    checkPath(path);
    const { value, code, message } = JSON.parse(file(operation, JSON.stringify([path, ...rest])));
    if (code !== undefined) throw Object.assign(new Error(message), { code });
    return value;
  };

  const allowOnly = (options, ...allowed) => {
    const unknown = Object.keys(options).find((name) => !allowed.includes(name));
    if (unknown !== undefined) throw new Error(`Zut doesn't support the option "${unknown}" yet`);
  };

  // What reading a file gives: bytes that can turn themselves into text.
  class Buffer extends Uint8Array {
    toString() {
      return new TextDecoder().decode(this);
    }
  }

  const bytesToBinary = (bytes) => {
    const size = 8192;
    const chunks = Array.from({ length: Math.ceil(bytes.length / size) }, (_, index) =>
      String.fromCharCode(...bytes.subarray(index * size, (index + 1) * size)),
    );
    return chunks.join("");
  };

  const toBinary = (data) =>
    bytesToBinary(typeof data === "string" ? new TextEncoder().encode(data) : data);

  const readFileSync = (path, options = {}) => {
    const { encoding, ...rest } = typeof options === "string" ? { encoding: options } : options;
    allowOnly(rest);
    if (!["utf8", "utf-8", null, undefined].includes(encoding)) {
      throw new Error(`Zut doesn't support the encoding "${encoding}" yet`);
    }
    const binary = run("read", path);
    const buffer = Buffer.from(binary, (character) => character.charCodeAt(0));
    return encoding ? buffer.toString() : buffer;
  };

  const writeFileSync = (path, data) => void run("write", path, toBinary(data));
  const appendFileSync = (path, data) => void run("append", path, toBinary(data));

  const readdirSync = (path, options = {}) => {
    allowOnly(options);
    return run("readDirectory", path);
  };

  const mkdirSync = (path, options = {}) => {
    allowOnly(options, "recursive");
    run(options.recursive ? "makeDirectories" : "makeDirectory", path);
  };

  const rmSync = (path, options = {}) => {
    allowOnly(options, "recursive");
    run(options.recursive ? "removeAll" : "remove", path);
  };

  const unlinkSync = (path) => void run("remove", path);
  const renameSync = (from, to) => void run("rename", from, to);
  const copyFileSync = (from, to) => void run("copy", from, to);
  const linkSync = (target, path) => void run("link", target, path);
  const symlinkSync = (target, path) => void run("symlink", target, path);
  const chmodSync = (path, mode) => void run("changeMode", path, mode);

  // Node counts plain numbers in seconds, and dates in milliseconds.
  const milliseconds = (time) => (time instanceof Date ? time.getTime() : Number(time) * 1000);
  const utimesSync = (path, accessed, modified) =>
    void run("changeTimes", path, milliseconds(accessed), milliseconds(modified));

  // The part of `mode` that says what kind of thing it is.
  const kind = (stats) => stats.mode & 0o170000;

  class Stats {
    constructor(fields) {
      Object.assign(this, fields);
    }
    isFile() {
      return kind(this) === 0o100000;
    }
    isDirectory() {
      return kind(this) === 0o040000;
    }
    isSymbolicLink() {
      return kind(this) === 0o120000;
    }
  }

  const statSync = (path) => new Stats(run("stat", path));
  const lstatSync = (path) => new Stats(run("lstat", path));

  // node:path, for Linux and macOS

  const normalize = (path) => {
    checkPath(path);
    const isAbsolute = path.startsWith("/");
    const parts = path.split("/").reduce((kept, part) => {
      if (part === "" || part === ".") return kept;
      if (part !== "..") return [...kept, part];
      if (kept.length > 0 && kept.at(-1) !== "..") return kept.slice(0, -1);
      return isAbsolute ? kept : [...kept, ".."];
    }, []);

    const end = path.endsWith("/") && parts.length > 0 ? "/" : "";
    const joined = parts.join("/") + end;
    return isAbsolute ? `/${joined}` : joined || (path.endsWith("/") ? "./" : ".");
  };

  const resolve = (...paths) => {
    paths.forEach(checkPath);
    const full = [workingDirectory(), ...paths].reduce((base, path) =>
      path.startsWith("/") ? path : `${base}/${path}`,
    );
    return normalize(full).replace(/(.)\/$/, "$1");
  };

  // node:process, which is also a global

  const process = {
    cwd: () => workingDirectory(),
    exit: (code = 0) => void exit(code),
    stdout: { write: (text) => void write("stdout", text) },
    stderr: { write: (text) => void write("stderr", text) },
  };

  // `import fs from "node:fs"` and `import { statSync } from "node:fs"` both work.
  const withDefault = (names) => ({ ...names, default: names });

  return {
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
      readFile: async (...args) => readFileSync(...args),
      readdir: async (...args) => readdirSync(...args),
    }),
    "node:path": withDefault({ normalize, resolve }),
    "node:process": withDefault(process),
  };
})
