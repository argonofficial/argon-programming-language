/*
 * Argon: a middleweight general-purpose language with a bytecode compiler and a stack-based VM.
 * Copyright (C) 2026 Jeck Christopher Anog
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 */

//! Regression tests for the fixes and warnings added in 1.0.0.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("argon-release-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn argon(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_argon"))
        .args(args)
        .current_dir(dir)
        .env_remove("ARGON_WARNINGS")
        .output()
        .unwrap()
}

/// Runs a program on the VM and the interpreter, which must both succeed and print `expected`.
fn both(name: &str, source: &str, expected: &str) {
    let dir = workspace(name);
    std::fs::write(dir.join("t.arg"), source).unwrap();
    for args in [&["run", "t.arg"][..], &["run", "-i", "t.arg"][..]] {
        let out = argon(&dir, args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {:?} {stderr}", out.status);
        assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{args:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Runs a program that must fail cleanly (exit code 1) with `needle` in the message.
fn fails(name: &str, source: &str, needle: &str) {
    let dir = workspace(name);
    std::fs::write(dir.join("t.arg"), source).unwrap();
    for args in [&["run", "t.arg"][..], &["run", "-i", "t.arg"][..]] {
        let out = argon(&dir, args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(stderr.contains(needle), "{args:?}: {stderr}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn long_linked_structures_are_freed_without_crashing() {
    both(
        "chains",
        "struct N { next: Any }\nenum L { Nil, C(Any) }\n\
         let s: Any = null\nlet e: Any = L.Nil\nlet f: Any = fn() { return 0 }\n\
         for i in 0..<300000 {\n s = N(s)\n e = L.C(e)\n let g = f\n f = fn() { return g }\n}\n\
         outln(\"ok\")\n",
        "ok\n",
    );
}

#[test]
fn deep_values_compare_correctly() {
    both(
        "equality",
        "enum L { Nil, C(Any) }\nlet a: Any = L.Nil\nlet b: Any = L.Nil\nlet x: Any = []\nlet y: Any = []\n\
         for i in 0..<200000 {\n a = L.C(a)\n b = L.C(b)\n x = [x]\n y = [y]\n}\n\
         outln(a == b, x == y, a == L.C(a))\n",
        "true true false\n",
    );
}

#[test]
fn long_task_chains_finish() {
    both(
        "tasks",
        "from tasks import all, race, sleep\nlet a = sleep(0)\nlet r = sleep(0)\n\
         for i in 0..<40000 {\n a = all([a])\n r = race([r])\n}\nawait a\nawait r\noutln(\"ok\")\n",
        "ok\n",
    );
}

#[test]
fn a_very_long_interpolated_string_works() {
    let source = format!("outln(f\"{}\".length)\n", "{1}".repeat(70_000));
    both("fstring", &source, "70000\n");
}

#[test]
fn copying_a_file_onto_itself_keeps_it() {
    let dir = workspace("copy");
    std::fs::write(dir.join("data.txt"), "keep me").unwrap();
    std::fs::write(dir.join("t.arg"), "from io import copy\ncopy(\"data.txt\", \"./data.txt\")\n").unwrap();
    let out = argon(&dir, &["run", "t.arg"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("same file"));
    assert_eq!(std::fs::read_to_string(dir.join("data.txt")).unwrap(), "keep me");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn build_never_overwrites_its_source() {
    let dir = workspace("build");
    std::fs::write(dir.join("t.arg"), "outln(1)\n").unwrap();
    let out = argon(&dir, &["build", "t.arg", "-o", "./t.arg"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(dir.join("t.arg")).unwrap(), "outln(1)\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_url_cannot_smuggle_in_extra_lines() {
    fails(
        "url",
        "from network import http_get\nhttp_get(\"http://127.0.0.1:9/a\\r\\nX-Extra: 1\")\n",
        "control characters",
    );
}

#[test]
fn a_bytecode_file_with_too_many_locals_is_rejected() {
    let mut chunk = argon::compile_source("outln(1)").unwrap();
    chunk.local_count = u32::MAX;
    let error = argon::Chunk::from_bytes(&chunk.to_bytes()).unwrap_err();
    assert!(error.message.contains("too many local variables"), "{}", error.message);
}

#[test]
fn suspicious_code_is_warned_about_but_still_runs() {
    let dir = workspace("warnings");
    let source = "fn f() -> Int {\n return 1\n outln(\"never\")\n}\nlet x = 1\nx = x\n\
                  contain { raise \"boom\" } recover e { }\noutln(f())\n";
    std::fs::write(dir.join("t.arg"), source).unwrap();
    for args in [&["run", "t.arg"][..], &["run", "-i", "t.arg"][..]] {
        let out = argon(&dir, args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n");
        for category in ["UnreachableCode", "SelfAssignment", "SilentError"] {
            assert!(stderr.contains(&format!("warning[{category}]")), "{stderr}");
        }
    }
    let quiet = Command::new(env!("CARGO_BIN_EXE_argon"))
        .args(["run", "t.arg"])
        .current_dir(&dir)
        .env("ARGON_WARNINGS", "0")
        .output()
        .unwrap();
    assert!(quiet.stderr.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_long_else_if_chain_can_be_checked() {
    let source = format!("let a = 1\nif a == 0 {{}}{}", " else if a == 0 {}".repeat(5_000));
    assert!(argon::lint::check_source(&source).is_empty());
}

#[test]
fn documented_version_matches_the_package() {
    let version = env!("CARGO_PKG_VERSION");
    let readme = include_str!("../README.md");
    assert!(readme.contains(&format!("version-{version}-")), "update the version badge in README.md");
}
