//! Isolated workspaces that a test can break.
#![allow(dead_code)] // each test file uses a part of this

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

const WORKSPACE: &str = r#"
[workspace]
resolver = "3"
members = ["crates/blackcrows-core", "crates/blackcrows-engine"]
exclude = ["tools"]

[workspace.package]
version = "0.0.0"
edition = "2024"
rust-version = "1.100"
license = "Apache-2.0"
publish = false
"#;

const PACKAGE: &str = "
version.workspace = true
edition.workspace = true
rust-version.workspace = true
license.workspace = true
publish.workspace = true

[dependencies]
";

/// A small workspace with the same shape as the real one, in its own git
/// repository. It is written here, not copied, so that a mistake in the real
/// crates fails their own check and not these tests as well.
pub struct Fixture(pub PathBuf);

impl Fixture {
    pub fn new(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = std::fs::remove_dir_all(&root);
        copy(
            &repository().join("tools/checks"),
            &root.join("tools/checks"),
        );
        let fixture = Self(root);
        fixture.write("tools/checks/core-dependencies.json", "[]");
        fixture.write("Cargo.toml", WORKSPACE);
        fixture.write(
            "rust-toolchain.toml",
            "[toolchain]\nchannel = \"1.100.0\"\n",
        );
        let core = format!("[package]\nname = \"blackcrows-core\"{PACKAGE}");
        fixture.write("crates/blackcrows-core/Cargo.toml", &core);
        fixture.write(
            "crates/blackcrows-core/src/lib.rs",
            "//! Core.\n#![no_std]\n#![forbid(unsafe_code)]\n",
        );
        let engine = format!("[package]\nname = \"blackcrows-engine\"{PACKAGE}");
        fixture.write(
            "crates/blackcrows-engine/Cargo.toml",
            &format!("{engine}blackcrows-core = {{ path = \"../blackcrows-core\" }}\n"),
        );
        fixture.write("crates/blackcrows-engine/src/lib.rs", "//! Engine.\n");
        let lock = Command::new(env!("CARGO"))
            .args(["generate-lockfile", "--offline"])
            .current_dir(&fixture.0)
            .status()
            .unwrap();
        assert!(lock.success());
        fixture.git(&["init", "--quiet"]);
        fixture.commit("clean");
        fixture
    }

    pub fn write(&self, file: &str, content: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn replace(&self, file: &str, from: &str, to: &str) {
        let content = std::fs::read_to_string(self.0.join(file)).unwrap();
        assert!(content.contains(from), "{file} does not contain {from:?}");
        self.write(file, &content.replacen(from, to, 1));
    }

    pub fn append(&self, file: &str, line: &str) {
        let content = std::fs::read_to_string(self.0.join(file)).unwrap();
        self.write(file, &format!("{content}\n{line}\n"));
    }

    pub fn git(&self, args: &[&str]) {
        let identity = [
            "-c",
            "user.name=Example",
            "-c",
            "user.email=example@example.com",
        ];
        let status = Command::new("git")
            .args(identity)
            .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath="])
            .args(args)
            .current_dir(&self.0)
            .status()
            .unwrap();
        assert!(status.success());
    }

    pub fn commit(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message", message]);
    }

    /// Runs one of our checks here. Returns whether it passed and its output.
    pub fn check(&self, args: &[&str]) -> (bool, String) {
        self.run(Command::new(env!("CARGO_BIN_EXE_repo-checks")).args(args))
    }

    pub fn run(&self, command: &mut Command) -> (bool, String) {
        let output = command.current_dir(&self.0).output().unwrap();
        let text = [output.stdout, output.stderr].concat();
        (
            output.status.success(),
            String::from_utf8_lossy(&text).into_owned(),
        )
    }

    pub fn passes(&self, args: &[&str]) {
        let (passed, output) = self.check(args);
        assert!(passed, "{args:?} should pass: {output}");
    }

    pub fn fails(&self, args: &[&str], because: &str) {
        let (passed, output) = self.check(args);
        assert!(!passed, "{args:?} should fail");
        assert!(
            output.contains(because),
            "expected {because:?} in: {output}"
        );
    }
}

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let name = entry.unwrap().file_name();
            if name != "target" {
                copy(&from.join(&name), &to.join(&name));
            }
        }
    } else {
        std::fs::copy(from, to).unwrap();
    }
}
