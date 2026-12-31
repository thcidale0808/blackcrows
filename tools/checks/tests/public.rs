//! The privacy checks. Every value here is made up, and is put together at run
//! time so that this file passes the checks it tests.

mod support;
use std::process::Command;
use support::{Fixture, repository};

#[test]
fn a_clean_repository_passes() {
    Fixture::new("public-clean").passes(&["home-paths"]);
}

#[test]
fn home_paths_fail() {
    let cases = [
        ["see /", "Users/example/notes"].concat(),
        ["\"/", "home/example\""].concat(),
        ["file:///", "home/example"].concat(),
        ["C:\\", "Users\\example"].concat(),
        ["C:\\\\", "Users\\\\example"].concat(),
    ];
    for (number, line) in cases.iter().enumerate() {
        let copy = Fixture::new(&format!("home-{number}"));
        copy.write("note.txt", line);
        copy.fails(&["home-paths"], "note.txt:1: absolute home-folder path");
    }
}

#[test]
fn ordinary_paths_pass() {
    let copy = Fixture::new("ordinary");
    copy.write(
        "note.txt",
        "https://example.com/home/page ~/notes src/home/page.rs /usr/bin/env",
    );
    copy.passes(&["home-paths"]);
}

#[test]
fn a_home_path_removed_later_still_fails() {
    let copy = Fixture::new("home-history");
    copy.write("note.txt", &["/", "Users/example"].concat());
    copy.commit("add");
    std::fs::remove_file(copy.0.join("note.txt")).unwrap();
    copy.commit("remove");
    copy.fails(&["home-paths"], "history");

    let copy = Fixture::new("home-message");
    copy.git(&[
        "commit",
        "--quiet",
        "--allow-empty",
        "-m",
        &["at /", "home/example"].concat(),
    ]);
    copy.fails(&["home-paths"], "commit message");
}

#[test]
fn private_names_come_from_a_file_outside_the_repository() {
    let copy = Fixture::new("names");
    let list = copy.0.with_extension("list");
    let name = ["Zyx", "xel Corp"].concat();
    std::fs::write(&list, format!("# made up\n\n{name}\n")).unwrap();
    let args = ["private-names", list.to_str().unwrap()];
    copy.passes(&args);

    copy.write(
        "note.txt",
        &format!("made for {}ORATION", name.to_uppercase()),
    );
    copy.fails(&args, "note.txt:1: private name from line 3 of the list");
    let (_, output) = copy.check(&args);
    assert!(
        !output.to_lowercase().contains(&name.to_lowercase()),
        "the name was printed: {output}"
    );
    copy.commit("add");
    std::fs::remove_file(copy.0.join("note.txt")).unwrap();
    copy.commit("remove");
    copy.fails(&args, "history");

    std::fs::write(&list, "\n").unwrap();
    copy.fails(&args, "empty");
    copy.write("names.list", "example");
    copy.fails(&["private-names", "names.list"], "outside the repository");
}

/// Runs a script of the real repository inside a fixture.
fn script(copy: &Fixture, name: &str, args: &[&str]) -> (bool, String) {
    copy.run(Command::new(repository().join("scripts").join(name)).args(args))
}

#[test]
#[ignore = "needs scripts/install-tools.sh"]
fn a_planted_secret_fails_even_after_it_is_removed() {
    let copy = Fixture::new("secret");
    let (passed, output) = script(&copy, "check-secrets.sh", &[]);
    assert!(passed, "{output}");

    let value = ["q7Zp2Lx9", "Vt4Kc8Wm", "3Rb6Ny1H", "s5Jd0Gf"].concat();
    copy.write("settings.txt", &format!("api_key = \"{value}\"\n"));
    copy.commit("add");
    std::fs::remove_file(copy.0.join("settings.txt")).unwrap();
    copy.commit("remove");
    let (passed, output) = script(&copy, "check-secrets.sh", &[]);
    assert!(!passed && output.contains("generic-api-key"), "{output}");
    assert!(!output.contains(&value), "the secret was printed");
}

#[test]
#[ignore = "needs scripts/install-tools.sh and the network"]
fn a_known_vulnerability_fails() {
    let copy = Fixture::new("vulnerable");
    let (passed, output) = script(&copy, "check-dependencies.sh", &["advisories"]);
    assert!(passed, "{output}");

    copy.append(
        "crates/blackcrows-engine/Cargo.toml",
        "[dependencies.time]\nversion = \"=0.1.43\"",
    );
    lock(&copy);
    let (passed, output) = script(&copy, "check-dependencies.sh", &["advisories"]);
    assert!(!passed && output.contains("RUSTSEC-2020-0071"), "{output}");
}

#[test]
#[ignore = "needs scripts/install-tools.sh"]
fn a_conflicting_licence_fails() {
    let copy = Fixture::new("licence");
    let (passed, output) = script(&copy, "check-dependencies.sh", &["licenses"]);
    assert!(passed, "{output}");

    copy.write(
        "tools/copyleft/Cargo.toml",
        "[package]\nname = \"copyleft\"\nversion = \"1.0.0\"\nlicense = \"GPL-3.0-only\"\n[workspace]",
    );
    copy.write("tools/copyleft/src/lib.rs", "");
    copy.append(
        "crates/blackcrows-engine/Cargo.toml",
        "[dependencies.copyleft]\npath = \"../../tools/copyleft\"",
    );
    lock(&copy);
    let (passed, output) = script(&copy, "check-dependencies.sh", &["licenses"]);
    assert!(!passed && output.contains("GPL-3.0-only"), "{output}");
}

fn lock(copy: &Fixture) {
    let (passed, output) = copy.run(Command::new(env!("CARGO")).arg("generate-lockfile"));
    assert!(passed, "{output}");
}
