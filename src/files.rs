//! Everything that touches the disk on a program's behalf.
//!
//! Each function checks its permission here, in Rust, so JavaScript can't skip it.

use crate::{
    jsc::Native,
    runtime::{Options, Permission},
};
use serde_json::{Value as Json, json};
use std::cell::Cell;
use tokio::fs;

thread_local! {
    pub static OPTIONS: Cell<Options> =
        const { Cell::new(Options { read: Permission::Denied, write: Permission::Denied }) };
}

/// What an operation sends back: a value, or the message of an `Error`.
pub type Outcome = Result<Json, String>;

pub enum FileOperation {
    ReadText(String),
    ReadDirectory(String),
    WriteText(String, String),
}

impl FileOperation {
    pub async fn run(self) -> Outcome {
        match self {
            Self::ReadText(path) => {
                may_read(&path)?;
                let text = fs::read_to_string(&path).await.map_err(cannot("read", &path))?;
                Ok(Json::from(text))
            }
            Self::ReadDirectory(path) => {
                may_read(&path)?;
                let names = names_in(&path).await.map_err(cannot("read", &path))?;
                Ok(Json::from(names))
            }
            Self::WriteText(path, text) => {
                may_write(&path)?;
                fs::write(&path, text).await.map_err(cannot("write to", &path))?;
                Ok(Json::Null)
            }
        }
    }
}

/// The names in a directory, sorted because the system's order is arbitrary.
async fn names_in(path: &str) -> std::io::Result<Vec<String>> {
    let mut entries = fs::read_dir(path).await?;
    let mut names = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

pub struct ReadTextSync;

impl Native for ReadTextSync {
    fn call(arguments: Vec<String>) -> String {
        let path = arguments.first().map(String::as_str).unwrap_or_default();
        let read = || std::fs::read_to_string(path).map_err(cannot("read", path));

        match may_read(path).and_then(|()| read()) {
            Ok(text) => json!({ "text": text }).to_string(),
            Err(message) => json!({ "error": message }).to_string(),
        }
    }
}

fn may_read(path: &str) -> Result<(), String> {
    match OPTIONS.get().read {
        Permission::Allowed => Ok(()),
        Permission::Denied => Err(format!("reading {path} needs --allow-read")),
    }
}

fn may_write(path: &str) -> Result<(), String> {
    match OPTIONS.get().write {
        Permission::Allowed => Ok(()),
        Permission::Denied => Err(format!("writing to {path} needs --allow-write")),
    }
}

fn cannot(verb: &str, path: &str) -> impl Fn(std::io::Error) -> String {
    move |error| format!("can't {verb} {path}: {error}")
}
