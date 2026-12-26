//! Runs the real binary against the programs in `tests/fixtures`.

use std::{
    env, fs,
    process::{Command, Output},
};

fn zut(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_zut"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
        .args(args)
        .output()
        .expect("Zut should start")
}

fn prints(file: &str, expected: &[&str]) {
    let output = zut(&["run", file]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{file} failed: {stderr}");
    assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
}

fn fails(args: &[&str], expected: &[&str]) {
    let output = zut(args);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{args:?} should have failed");
    for text in expected {
        assert!(stderr.contains(text), "expected {text:?} in:\n{stderr}");
    }
}

#[test]
fn tail_calls_dont_grow_the_stack() {
    prints("tail-calls.ts", &["true"]);
}

#[test]
fn cycles_run_even_with_top_level_await() {
    prints("cycle/main.ts", &["b runs first", "a runs second", "hello zut!"]);
}

#[test]
fn slow_modules_load_side_by_side() {
    let expected = ["first starts", "second starts", "second ends", "first ends", "1 2"];
    prints("top-level-await.ts", &expected);
}

#[test]
fn every_kind_of_export() {
    let expected = [
        "live 1 1",
        "shorthand { count: 1 }",
        "default anonymous class 42",
        "enum 1 { sides: 3 }",
        "this undefined",
        "tag a|b1",
        r#"names ["Colour", "count", "default", "increment", "one", "self", "tag", "total", "two"]"#,
        "shadowed",
        "meta true true",
    ];
    prints("exports/main.ts", &expected);
}

#[test]
fn timers_fire_in_order() {
    prints("timers.ts", &["now", "microtask", "a", "b", "later"]);
}

#[test]
fn console_shows_values() {
    let expected = [
        r#"text 1 2n null undefined [1, "two"] Point { x: 1, y: 2 } Map { "k" => Set { 1 } }"#,
        r#"{ name: "loop", self: [circular] } {} [function (anonymous)] Symbol(s) Error: shown {}"#,
    ];
    prints("show.ts", &expected);
}

#[test]
fn files_work_like_nodes() {
    let directory = env::temp_dir().join(format!("zut-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let program = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/files.ts");
    let run = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_zut"))
            .current_dir(&directory)
            .args([&["run"], flags, &[program]].concat())
            .output()
            .unwrap()
    };

    for flags in [&[][..], &["--allow-read"]] {
        let stderr = String::from_utf8(run(flags).stderr).unwrap();
        assert!(stderr.contains("EACCES: this needs --allow-write"), "{stderr}");
        assert!(stderr.contains("files.ts:13"), "{stderr}");
    }

    let output = run(&["--allow-read", "--allow-write"]);
    fs::remove_dir_all(&directory).unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    let expected = [
        "[195, 167, 97, 32, 240, 159, 142, 137, 0, 255]",
        r#"["b", "link.txt", "one.txt", "three.txt"]"#,
        "600 10000 20000 10",
        "true true",
        "true",
        "ENOENT EEXIST",
        "EISDIR EISDIR",
        "[]",
        "a/c/ /a/c true",
    ];
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(stdout.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn import_loads_modules_while_running() {
    let expected = [
        "before",
        "lazy runs once",
        "lazy true",
        "./nowhere.ts true",
        "./throws-early.ts true",
        "./missing-export.ts true",
        "node:nope true",
        "after",
    ];
    prints("dynamic-import.ts", &expected);
}

#[test]
fn our_names_never_clash_with_the_programs() {
    prints("names.ts", &["0 mine too even this true"]);
}

#[test]
fn text_bytes_and_exit_codes() {
    let output = zut(&["run", "text.ts"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "8 ça 🎉\nenV0 zut\nno newline, then exit\n");
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn reading_needs_permission() {
    fails(&["run", "read.ts"], &["EACCES: this needs --allow-read", "read.ts:3"]);

    let output = zut(&["run", "--allow-read", "read.ts"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = r#"["a.ts", "b.ts", "main.ts", "slow.ts"]"#;
    assert_eq!(stdout, format!("{expected}\nthrow new Error(\"too early\");\n30 30\n"));
}

#[test]
fn errors_point_at_the_typescript() {
    fails(
        &["run", "throws.ts"],
        &["TypeError: oh no", "inner (file://", "throws.ts:6:", "throws.ts:10:"],
    );
    fails(&["run", "syntax-error.ts"], &["syntax-error.ts", "2:11"]);
}

#[test]
fn problems_are_reported() {
    fails(&["run", "missing-export.ts"], &["answer.ts has no export called \"nope\""]);
    fails(&["run", "stuck.ts"], &["still waiting in file://", "stuck.ts"]);
    fails(&["run", "unhandled.ts"], &["Error: forgotten"]);
    fails(&["run", "nowhere.ts"], &["can't find nowhere.ts"]);
}
