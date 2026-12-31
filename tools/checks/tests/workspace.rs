//! The crate checks pass on a clean workspace and fail on each broken one. CI
//! runs the same checks on the real workspace as separate steps.

mod support;
use support::Fixture;

const CORE: &str = "crates/blackcrows-core/src/lib.rs";
const MANIFEST: &str = "crates/blackcrows-core/Cargo.toml";
const APPROVED: &str = "tools/checks/core-dependencies.json";

#[test]
fn a_clean_workspace_passes() {
    let copy = Fixture::new("clean");
    for check in ["layout", "core", "terms"] {
        copy.passes(&[check]);
    }
}

#[test]
fn core_source_reaching_outside_fails() {
    let cases = [
        (
            "network",
            "extern crate std; fn f() { let _ = std::net::TcpStream::connect(\"\"); }",
            "network",
        ),
        (
            "file",
            "extern crate std; fn f() { let _ = std::fs::read(\"\"); }",
            "file access",
        ),
        (
            "clock",
            "extern crate std; fn f() { let _ = std::time::SystemTime::now(); }",
            "clock",
        ),
        (
            "random",
            "extern crate std; fn f() { let _ = std::hash::RandomState::new(); }",
            "randomness",
        ),
        (
            "alias",
            "extern crate std as s; use s::time as t;",
            "standard library",
        ),
        ("raw", "extern crate r#std as s;", "standard library"),
        ("include", "include!(\"../other.rs\");", "include!"),
        (
            "include-alias",
            "use core::include as inc; inc!(\"../other.txt\");",
            "include!",
        ),
        ("path", "#[path = \"../other.rs\"] mod other;", "#[path]"),
        (
            "cfg-path",
            "#[cfg_attr(all(), path = \"../other.rs\")] mod other;",
            "#[path]",
        ),
    ];
    for (name, line, because) in cases {
        let copy = Fixture::new(&format!("source-{name}"));
        copy.append(CORE, line);
        copy.fails(&["core"], because);
    }
}

#[test]
fn a_nested_core_module_is_checked() {
    let copy = Fixture::new("nested");
    copy.append(CORE, "mod a;");
    copy.write("crates/blackcrows-core/src/a/mod.rs", "extern crate std;");
    copy.fails(&["core"], "standard library");
}

#[test]
fn comments_and_strings_do_not_count_as_use() {
    let copy = Fixture::new("comments");
    copy.append(
        CORE,
        "/* std::fs */ const _A: &str = \"std::fs\"; // std::net",
    );
    copy.passes(&["core"]);
}

#[test]
fn the_core_must_stay_no_std_and_safe() {
    for (name, attribute) in [
        ("no-std", "#![no_std]"),
        ("safe", "#![forbid(unsafe_code)]"),
    ] {
        let copy = Fixture::new(name);
        copy.replace(CORE, attribute, "");
        copy.fails(&["core"], attribute);
    }
}

#[test]
fn the_core_may_not_have_a_build_script() {
    let copy = Fixture::new("build-script");
    copy.write("crates/blackcrows-core/build.rs", "fn main() {}");
    copy.fails(&["core"], "custom-build");
}

/// Adds an empty stand-in package, so that no test needs the network.
fn depend_on(copy: &Fixture, name: &str, source: &str) {
    stand_in(copy, name, source, "");
    copy.append(
        MANIFEST,
        &format!("[dependencies.{name}]\npath = \"../../tools/{name}\""),
    );
}

fn stand_in(copy: &Fixture, name: &str, source: &str, dependencies: &str) {
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"1.0.0\"\n[dependencies]\n{dependencies}"
    );
    copy.write(&format!("tools/{name}/Cargo.toml"), &manifest);
    copy.write(&format!("tools/{name}/src/lib.rs"), source);
}

fn approve(copy: &Fixture, name: &str, accepted: &str) {
    let entry = format!(
        r#"[{{"name":"{name}","version":"1.0.0","reason":"test","accepted":[{accepted}]}}]"#
    );
    copy.write(APPROVED, &entry);
}

#[test]
fn a_banned_dependency_of_each_kind_fails_even_if_approved() {
    let cases = [
        ("rusqlite", "database"),
        ("reqwest", "network"),
        ("tokio", "async runtime"),
        ("tempfile", "file access"),
        ("quanta", "clock"),
        ("rand", "randomness"),
        ("libc", "system calls"),
    ];
    for (name, because) in cases {
        let copy = Fixture::new(&format!("dependency-{name}"));
        depend_on(&copy, name, "");
        approve(&copy, name, "");
        copy.fails(&["core"], &format!("{name} 1.0.0: {because}"));
    }
}

#[test]
fn an_indirect_dependency_is_checked() {
    let copy = Fixture::new("indirect");
    stand_in(&copy, "rusqlite", "", "");
    stand_in(&copy, "helper", "", "rusqlite = { path = \"../rusqlite\" }");
    copy.append(
        MANIFEST,
        "[target.'cfg(windows)'.dependencies]\nhelper = { path = \"../../tools/helper\" }",
    );
    approve(&copy, "helper", "");
    copy.fails(&["core"], "rusqlite 1.0.0: database");
}

#[test]
fn a_dependency_needs_approval_and_its_outside_calls_need_accepting() {
    let copy = Fixture::new("approval");
    depend_on(
        &copy,
        "helper",
        "pub fn f() { let _ = std::fs::read(\"\"); }",
    );
    copy.fails(
        &["core"],
        "helper 1.0.0, which is not in core-dependencies.json",
    );
    approve(&copy, "helper", "");
    copy.fails(&["core"], "helper 1.0.0: file access");
    approve(&copy, "helper", "\"file access\"");
    copy.passes(&["core"]);
}

/// Without this, a macro could write `std::fs` into the core unseen.
#[test]
fn a_macro_dependency_needs_approval_and_its_generated_code_accepting() {
    let copy = Fixture::new("macro");
    let manifest = "tools/helper/Cargo.toml";
    let generator = "generator = { path = \"../generator\" }";
    stand_in(&copy, "generator", "", "");
    stand_in(&copy, "helper", "", generator);
    copy.append(manifest, "[lib]\nproc-macro = true");
    copy.append(
        MANIFEST,
        "[dependencies.helper]\npath = \"../../tools/helper\"",
    );
    copy.fails(
        &["core"],
        "helper 1.0.0, which is not in core-dependencies.json",
    );
    copy.fails(
        &["core"],
        "generator 1.0.0, which is not in core-dependencies.json",
    );
    copy.replace(manifest, generator, "");
    approve(&copy, "helper", "");
    copy.fails(&["core"], "helper 1.0.0: generated code");
    approve(&copy, "helper", "\"generated code\"");
    copy.passes(&["core"]);
}

#[test]
fn a_dependency_with_a_build_script_needs_its_generated_code_accepting() {
    let copy = Fixture::new("dependency-build-script");
    depend_on(&copy, "helper", "");
    copy.write("tools/helper/build.rs", "fn main() {}");
    approve(&copy, "helper", "");
    copy.fails(&["core"], "helper 1.0.0: generated code");
}

#[test]
fn build_and_test_dependencies_are_not_runtime() {
    let copy = Fixture::new("dev-dependency");
    stand_in(&copy, "rusqlite", "", "");
    copy.append(
        MANIFEST,
        "[dev-dependencies]\nrusqlite = { path = \"../../tools/rusqlite\" }",
    );
    copy.passes(&["core"]);
}

#[test]
fn layout_changes_fail() {
    let engine = "crates/blackcrows-engine/Cargo.toml";

    let copy = Fixture::new("extra-crate");
    copy.replace(
        "Cargo.toml",
        "members = [",
        "members = [\"crates/blackcrows-later\", ",
    );
    copy.write(
        "crates/blackcrows-later/Cargo.toml",
        "[package]\nname = \"blackcrows-later\"\npublish = false",
    );
    copy.write("crates/blackcrows-later/src/lib.rs", "");
    copy.fails(&["layout"], "must contain only");

    let copy = Fixture::new("no-core");
    copy.replace(
        engine,
        "blackcrows-core = { path = \"../blackcrows-core\" }",
        "",
    );
    copy.fails(
        &["layout"],
        "blackcrows-engine must depend on blackcrows-core",
    );

    // Cargo refuses the loop when the engine still depends on the core.
    let copy = Fixture::new("reversed");
    copy.replace(
        engine,
        "blackcrows-core = { path = \"../blackcrows-core\" }",
        "",
    );
    copy.replace(
        MANIFEST,
        "[dependencies]",
        "[dependencies]\nblackcrows-engine = { path = \"../blackcrows-engine\" }",
    );
    copy.fails(
        &["layout"],
        "blackcrows-core must not depend on blackcrows-engine",
    );

    let copy = Fixture::new("published");
    copy.replace(engine, "publish.workspace = true", "");
    copy.fails(&["layout"], "publish = false");

    let copy = Fixture::new("toolchain");
    copy.replace(
        "Cargo.toml",
        "rust-version = \"1.100\"",
        "rust-version = \"1.99\"",
    );
    copy.fails(&["layout"], "does not match rust-toolchain.toml");
}

#[test]
fn delivery_terms_fail_in_either_crate() {
    for (package, line) in [
        ("core", "struct PullRequest;"),
        ("engine", "// one ticket at a time"),
    ] {
        let copy = Fixture::new(&format!("terms-{package}"));
        copy.append(&format!("crates/blackcrows-{package}/src/lib.rs"), line);
        copy.fails(&["terms"], "software-delivery term");
    }
}
