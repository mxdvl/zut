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
        .expect("zut should start")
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
fn writing_needs_permission() {
    let directory = env::temp_dir().join(format!("zut-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let (program, target) = (directory.join("write.ts"), directory.join("out.txt"));
    let source = format!(
        "import {{ writeTextFile }} from \"zut:fs\";\nawait writeTextFile({target:?}, \"zut, ça marche 🎉\");"
    );
    fs::write(&program, source).unwrap();
    let program = program.to_str().unwrap();

    fails(&["run", program], &["needs --allow-write", "write.ts:2"]);
    assert!(!target.exists());

    let output = zut(&["run", "--allow-write", program]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(fs::read_to_string(&target).unwrap(), "zut, ça marche 🎉");

    fs::remove_dir_all(directory).unwrap();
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
