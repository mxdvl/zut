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
    prints("tail-calls.js", &["true"]);
}

#[test]
fn cycles_run_even_with_top_level_await() {
    prints("cycle/main.js", &["b runs first", "a runs second", "hello zut!"]);
}

#[test]
fn slow_modules_load_side_by_side() {
    let expected = ["first starts", "second starts", "second ends", "first ends", "1 2"];
    prints("top-level-await.js", &expected);
}

#[test]
fn every_kind_of_export() {
    let expected = [
        "live 1 1",
        "shorthand { count: 1 }",
        "default anonymous class 42",
        "this undefined",
        "tag a|b1",
        r#"names ["count", "default", "increment", "one", "self", "tag", "total", "two"]"#,
        "shadowed",
        "meta true true",
    ];
    prints("exports/main.js", &expected);
}

#[test]
fn code_without_semicolons() {
    let expected = r#"4 3 ["still separate", 1, 3]"#;
    prints("no-semicolons.js", &[expected]);
}

#[test]
fn timers_fire_in_order() {
    prints("timers.js", &["now", "microtask", "a", "b", "later"]);
}

#[test]
fn console_shows_values() {
    let expected = [
        r#"text 1 2n null undefined [1, "two"] Point { x: 1, y: 2 } Map { "k" => Set { 1 } }"#,
        r#"{ name: "loop", self: [circular] } {} [function (anonymous)] Symbol(s) Error: shown {}"#,
    ];
    prints("show.js", &expected);
}

#[test]
fn files_work_like_nodes() {
    let directory = env::temp_dir().join(format!("zut-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let program = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/files.js");
    let run = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_zut"))
            .current_dir(&directory)
            .args([&["run"], flags, &[program]].concat())
            .output()
            .unwrap()
    };

    for flags in [&[][..], &["--avec-env"]] {
        let stderr = String::from_utf8(run(flags).stderr).unwrap();
        assert!(stderr.contains("EACCES: this needs --avec-fs"), "{stderr}");
        assert!(stderr.contains("files.js:13"), "{stderr}");
    }

    let output = run(&["--avec-fs"]);
    fs::remove_dir_all(&directory).unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    let expected = [
        "[195, 167, 97, 32, 240, 159, 142, 137, 0, 255]",
        r#"["b", "link.txt", "one.txt", "three.txt"]"#,
        "600 10000 20000 10",
        "true true",
        "true",
        "ENOENT EEXIST",
        "EISDIR",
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
        "./nowhere.js true",
        "./throws-early.js true",
        "./missing-export.js true",
        "node:nope true",
        "after",
    ];
    prints("dynamic-import.js", &expected);
}

#[test]
fn our_names_never_clash_with_the_programs() {
    prints("names.js", &["0 mine too even this true"]);
}

#[test]
fn text_bytes_and_exit_codes() {
    let output = zut(&["run", "text.js"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "8 ça 🎉\nenV0 zut\nno newline, then exit\n");
    assert_eq!(output.status.code(), Some(3));
}

#[test]
fn reading_needs_permission() {
    fails(&["run", "read.js"], &["EACCES: this needs --avec-fs", "read.js:3"]);

    let output = zut(&["run", "--avec-fs", "read.js"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = r#"["a.js", "b.js", "main.js", "slow.js"]"#;
    assert_eq!(stdout, format!("{expected}\nthrow new Error(\"too early\");\n30 30\n"));
}

#[test]
fn arguments_go_to_the_program() {
    let output = zut(&["run", "arguments.js", "one", "--avec-fs", "--two"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(stdout, "[\"one\", \"--avec-fs\", \"--two\"] true\n");
}

#[test]
fn environment_needs_permission() {
    let run = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_zut"))
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
            .env("ZUT_TEST", "set")
            .args([&["run"], flags, &["environment.js"]].concat())
            .output()
            .unwrap()
    };

    let stderr = String::from_utf8(run(&["--avec-fs"]).stderr).unwrap();
    assert!(stderr.contains("this needs --avec-env"), "{stderr}");
    assert!(stderr.contains("environment.js:3"), "{stderr}");

    for flags in [["--avec-env"], ["--avec-tout"]] {
        let stdout = String::from_utf8(run(&flags).stdout).unwrap();
        assert_eq!(stdout, "set false\nchanged\n");
    }
}

#[test]
fn flags_are_checked() {
    fails(&["run", "--sans-souci", "show.js"], &["unknown flag --sans-souci", "--avec-tout"]);
    fails(&["run", "--avec-fs"], &["nothing to run"]);
}

#[test]
fn errors_point_at_the_right_line() {
    let expected = ["TypeError: oh no", "at inner (file://", "throws.js:7)", "throws.js:11"];
    fails(&["run", "throws.js"], &expected);
    fails(&["run", "syntax-error.js"], &["syntax-error.js", "2:11"]);
}

#[test]
fn problems_are_reported() {
    fails(&["run", "missing-export.js"], &["answer.js has no export called \"nope\""]);
    fails(&["run", "stuck.js"], &["still waiting in file://", "stuck.js"]);
    fails(&["run", "unhandled.js"], &["Error: forgotten"]);
    fails(&["run", "../run.rs"], &["only runs .js and .mjs"]);
    fails(&["run", "nowhere.js"], &["can't find nowhere.js"]);
}
