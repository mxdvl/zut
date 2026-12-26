//! The file operations behind `node:fs`. Each one blocks until it is done.
//!
//! Permissions are checked here, in Rust, so JavaScript can't skip them.

use crate::jsc::Native;
use nix::errno::Errno;
use serde_json::{Value as Json, json};
use std::{
    cell::Cell,
    fs::{self, File, FileTimes, Metadata, OpenOptions, Permissions},
    io::{self, Write},
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    time::{Duration, SystemTime},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Permission {
    Allowed,
    Denied,
}

#[derive(Clone, Copy)]
pub struct Options {
    pub read: Permission,
    pub write: Permission,
}

thread_local! {
    static OPTIONS: Cell<Options> =
        const { Cell::new(Options { read: Permission::Denied, write: Permission::Denied }) };
}

pub fn set_options(options: Options) {
    OPTIONS.set(options);
}

/// Called from JavaScript as `file(operation, arguments)`, with JSON both ways.
pub struct FileOperation;

impl Native for FileOperation {
    fn call(arguments: Vec<String>) -> String {
        let [operation, json] = arguments.as_slice() else { return String::new() };
        let arguments: Json = serde_json::from_str(json).unwrap_or_default();

        let outcome = check_permission(operation).and_then(|()| {
            run(operation, &arguments)
                .map_err(|error| Failure { code: code(&error), reason: error.to_string() })
        });
        match outcome {
            Ok(value) => json!({ "value": value }),
            Err(Failure { code, reason }) => json!({
                "code": code,
                "message": format!("{code}: {reason}, {operation} {}", arguments[0]),
            }),
        }
        .to_string()
    }
}

struct Failure {
    code: String,
    reason: String,
}

fn check_permission(operation: &str) -> Result<(), Failure> {
    let Options { read, write } = OPTIONS.get();
    let needed: &[(Permission, &str)] = match operation {
        "read" | "readDirectory" | "stat" | "lstat" => &[(read, "--allow-read")],
        "copy" | "link" => &[(read, "--allow-read"), (write, "--allow-write")],
        _ => &[(write, "--allow-write")],
    };

    match needed.iter().find(|(permission, _)| *permission == Permission::Denied) {
        None => Ok(()),
        Some((_, flag)) => {
            Err(Failure { code: "EACCES".to_string(), reason: format!("this needs {flag}") })
        }
    }
}

fn run(operation: &str, arguments: &Json) -> io::Result<Json> {
    let text = |index: usize| arguments[index].as_str().unwrap_or_default();
    let path = text(0);

    match operation {
        "read" => return Ok(Json::from(to_binary_string(&fs::read(path)?))),
        "readDirectory" => return names_in(path),
        "stat" => return Ok(describe(&fs::metadata(path)?)),
        "lstat" => return Ok(describe(&fs::symlink_metadata(path)?)),
        "write" => fs::write(path, from_binary_string(text(1)))?,
        "append" => OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?
            .write_all(&from_binary_string(text(1)))?,
        "makeDirectory" => fs::create_dir(path)?,
        "makeDirectories" => fs::create_dir_all(path)?,
        "remove" => fs::remove_file(path)?,
        "removeAll" => match fs::symlink_metadata(path)?.is_dir() {
            true => fs::remove_dir_all(path)?,
            false => fs::remove_file(path)?,
        },
        "rename" => fs::rename(path, text(1))?,
        "copy" => fs::copy(path, text(1)).map(|_| ())?,
        "link" => fs::hard_link(path, text(1))?,
        "symlink" => symlink(path, text(1))?,
        "changeMode" => {
            let mode = arguments[1].as_u64().unwrap_or_default() as u32;
            fs::set_permissions(path, Permissions::from_mode(mode))?;
        }
        "changeTimes" => {
            let times = FileTimes::new()
                .set_accessed(time(&arguments[1]))
                .set_modified(time(&arguments[2]));
            File::open(path)?.set_times(times)?;
        }
        unknown => return Err(io::Error::other(format!("unknown operation {unknown}"))),
    }
    Ok(Json::Null)
}

/// Sorted, because the system's own order is arbitrary.
fn names_in(path: &str) -> io::Result<Json> {
    let mut names = fs::read_dir(path)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<io::Result<Vec<String>>>()?;
    names.sort();
    Ok(Json::from(names))
}

/// The fields of Node's `fs.Stats` that programs use, under the same names.
fn describe(metadata: &Metadata) -> Json {
    let milliseconds =
        |seconds: i64, nanoseconds: i64| seconds as f64 * 1e3 + nanoseconds as f64 / 1e6;

    json!({
        "dev": metadata.dev(),
        "ino": metadata.ino(),
        "mode": metadata.mode(),
        "nlink": metadata.nlink(),
        "uid": metadata.uid(),
        "gid": metadata.gid(),
        "size": metadata.size(),
        "atimeMs": milliseconds(metadata.atime(), metadata.atime_nsec()),
        "mtimeMs": milliseconds(metadata.mtime(), metadata.mtime_nsec()),
        "ctimeMs": milliseconds(metadata.ctime(), metadata.ctime_nsec()),
    })
}

fn time(milliseconds: &Json) -> SystemTime {
    let milliseconds = milliseconds.as_f64().unwrap_or_default().max(0.0);
    SystemTime::UNIX_EPOCH + Duration::from_secs_f64(milliseconds / 1e3)
}

/// "ENOENT" and so on, which is what programs look at.
fn code(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(number) => format!("{:?}", Errno::from_raw(number)),
        None => "EINVAL".to_string(),
    }
}

// Bytes cross into JavaScript as strings with one character per byte.

fn to_binary_string(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| char::from(*byte)).collect()
}

fn from_binary_string(text: &str) -> Vec<u8> {
    text.chars().map(|character| character as u8).collect()
}
