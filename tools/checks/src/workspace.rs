//! Checks on the crates: layout, the core's boundary, and terminology.

use crate::{Findings, Result};
use proc_macro2::{TokenStream, TokenTree};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = "blackcrows-core";
const ENGINE: &str = "blackcrows-engine";

/// Packages the core may never use at run time, whatever a reviewer approves.
/// Anything not listed here still fails until it is approved.
const BANNED: &[(&str, &[&str])] = &[
    (
        "database",
        &[
            "diesel",
            "libsql",
            "mongodb",
            "mysql",
            "postgres",
            "redb",
            "redis",
            "rocksdb",
            "rusqlite",
            "sled",
            "sqlx",
            "tokio-postgres",
        ],
    ),
    (
        "network",
        &[
            "async-nats",
            "curl",
            "h2",
            "hyper",
            "nats",
            "quinn",
            "reqwest",
            "socket2",
            "tonic",
            "tungstenite",
            "ureq",
        ],
    ),
    (
        "async runtime",
        &[
            "async-executor",
            "async-global-executor",
            "async-std",
            "compio",
            "embassy-executor",
            "futures-executor",
            "glommio",
            "mio",
            "monoio",
            "pollster",
            "smol",
            "tokio",
        ],
    ),
    (
        "file access",
        &[
            "fs-err", "fs4", "glob", "ignore", "memmap2", "notify", "tempfile", "walkdir",
        ],
    ),
    ("clock", &["coarsetime", "instant", "quanta", "web-time"]),
    ("randomness", &["fastrand", "getrandom", "rand"]),
    ("system calls", &["libc", "nix", "rustix", "windows-sys"]),
];

/// Names that show source code reaching for something outside.
const CAPABILITIES: &[(&str, &[&str])] = &[
    (
        "network",
        &["net", "TcpListener", "TcpStream", "UdpSocket", "UnixStream"],
    ),
    ("async runtime", &["async_std", "smol", "tokio"]),
    ("file access", &["File", "OpenOptions", "fs"]),
    ("clock", &["Instant", "SystemTime"]),
    (
        "randomness",
        &["DefaultHasher", "RandomState", "getrandom", "random"],
    ),
    ("processes", &["Command", "process"]),
];

/// Words that belong to software delivery, not to a generic library.
const DELIVERY_TERMS: &[&str] = &[
    "backlog",
    "codebase",
    "deploy",
    "deployment",
    "git",
    "github",
    "gitlab",
    "jira",
    "sprint",
    "ticket",
    "tickets",
];
const DELIVERY_PHRASES: &[&str] = &["code review", "merge request", "pull request"];

pub fn layout(root: &Path) -> Result<Findings> {
    let metadata = Metadata::load(root)?;
    let mut findings = Findings::new();

    let members = metadata.members();
    let names: BTreeSet<&str> = members.iter().map(|p| text(p, "name")).collect();
    if names != BTreeSet::from([CORE, ENGINE]) {
        findings.push(format!(
            "the workspace must contain only {CORE} and {ENGINE}, found {names:?}"
        ));
    }
    for package in &members {
        if package["publish"] != serde_json::json!([]) {
            findings.push(format!(
                "{} must set publish = false",
                text(package, "name")
            ));
        }
    }

    let depends = |from: &str, to: &str, runtime: bool| {
        members
            .iter()
            .filter(|p| text(p, "name") == from)
            .flat_map(|p| list(p, "dependencies"))
            .any(|d| text(d, "name") == to && (!runtime || d["kind"].is_null()))
    };
    if !depends(ENGINE, CORE, true) {
        findings.push(format!("{ENGINE} must depend on {CORE}"));
    }
    if depends(CORE, ENGINE, false) {
        findings.push(format!("{CORE} must not depend on {ENGINE}"));
    }

    let pinned = read(&root.join("rust-toolchain.toml"))?;
    for package in &members {
        let minimum = text(package, "rust_version");
        if minimum.is_empty() || !pinned.contains(&format!("channel = \"{minimum}.0\"")) {
            findings.push(format!(
                "{}: rust-version {minimum:?} does not match rust-toolchain.toml",
                text(package, "name")
            ));
        }
    }
    Ok(findings)
}

pub fn core(root: &Path) -> Result<Findings> {
    let metadata = Metadata::load(root)?;
    let core = metadata
        .members()
        .into_iter()
        .find(|p| text(p, "name") == CORE)
        .ok_or_else(|| format!("{CORE} is not in the workspace"))?;
    let mut findings = core_source(root, core)?;
    let approved = Approved::load(&root.join("tools/checks/core-dependencies.json"))?;
    for package in metadata.runtime_dependencies(text(core, "id")) {
        findings.extend(dependency(package, &approved)?);
    }
    Ok(findings)
}

/// The core is `no_std`, so the compiler refuses the standard library. This
/// closes the ways around that: naming `std` again, unsafe code, a build
/// script, and code kept outside `src`. Macros from other packages are covered
/// by `dependency`.
fn core_source(root: &Path, package: &Value) -> Result<Findings> {
    let mut findings = Findings::new();
    let folder = root.join("crates").join(CORE).join("src");
    for target in list(package, "targets") {
        for kind in list(target, "kind").iter().filter_map(Value::as_str) {
            if !matches!(kind, "lib" | "test") {
                findings.push(format!("{CORE}: a {kind} target is not allowed"));
            }
        }
        let is_lib = list(target, "kind").iter().any(|k| k == "lib");
        if is_lib && !Path::new(text(target, "src_path")).ends_with("blackcrows-core/src/lib.rs") {
            findings.push(format!("{CORE}: the library must start at src/lib.rs"));
        }
    }

    let start = tokens(&folder.join("lib.rs"))?;
    let start: String = start.iter().map(|(token, _)| token.as_str()).collect();
    for attribute in ["#![no_std]", "#![forbid(unsafe_code)]"] {
        if !start.contains(attribute) {
            findings.push(format!("{CORE}: src/lib.rs must keep {attribute}"));
        }
    }

    for file in rust_files(&folder)? {
        let tokens = tokens(&file)?;
        let place = file.strip_prefix(root).unwrap_or(&file).display();
        for three in tokens.windows(3) {
            let line = three[0].1;
            match [&three[0].0, &three[1].0, &three[2].0].map(String::as_str) {
                // Not only `include!`, because `use` can give it another name.
                ["include", ..] => {
                    findings.push(format!("{place}:{line}: include! is not allowed"));
                }
                ["[" | ",", "path", "="] => {
                    findings.push(format!("{place}:{line}: #[path] is not allowed"));
                }
                _ => {}
            }
        }
        if let Some((_, line)) = tokens.iter().find(|(token, _)| token == "std") {
            let uses = capabilities(&tokens);
            findings.push(format!("{place}:{line}: uses the standard library"));
            for (kind, (name, line)) in uses {
                findings.push(format!("{place}:{line}: {kind} ({name})"));
            }
        }
    }
    Ok(findings)
}

/// A runtime dependency must be approved at its exact version, must not be a
/// banned package, and must not reach outside in a way nobody has reviewed.
fn dependency(package: &Value, approved: &Approved) -> Result<Findings> {
    let (name, version) = (text(package, "name"), text(package, "version"));
    if let Some((kind, _)) = BANNED.iter().find(|(_, names)| names.contains(&name)) {
        return Ok(vec![format!("{CORE} depends on {name} {version}: {kind}")]);
    }
    let accepted = approved.0.get(&(name.to_owned(), version.to_owned()));
    let mut findings = Findings::new();
    if accepted.is_none() {
        findings.push(format!(
            "{CORE} depends on {name} {version}, which is not in core-dependencies.json"
        ));
    }
    let mut uses = BTreeMap::new();
    for target in list(package, "targets") {
        let kinds = || list(target, "kind").iter().filter_map(Value::as_str);
        // Names in the source do not show what generated code will do.
        if let Some(kind) = kinds().find(|k| matches!(*k, "proc-macro" | "custom-build")) {
            uses.insert("generated code", (kind.to_owned(), 0));
        }
        let is_lib = kinds().any(|k| k.ends_with("lib") || k == "proc-macro");
        if let (true, Some(folder)) = (is_lib, Path::new(text(target, "src_path")).parent()) {
            for file in rust_files(folder)? {
                uses.extend(capabilities(&tokens(&file)?));
            }
        }
    }
    for (kind, (used, _)) in uses {
        if !accepted.is_some_and(|kinds| kinds.contains(kind)) {
            findings.push(format!(
                "{CORE} depends on {name} {version}: {kind} ({used})"
            ));
        }
    }
    Ok(findings)
}

pub fn terms(root: &Path) -> Result<Findings> {
    let mut findings = Findings::new();
    for file in files(&root.join("crates"))? {
        let content = read(&file)?;
        for (number, line) in content.lines().enumerate() {
            let words = words(line);
            let sentence = format!(" {} ", words.join(" "));
            let found = DELIVERY_TERMS
                .iter()
                .chain(DELIVERY_PHRASES)
                .filter(|term| sentence.contains(&format!(" {term} ")));
            for term in found {
                let place = file.strip_prefix(root).unwrap_or(&file).display();
                findings.push(format!(
                    "{place}:{}: software-delivery term {term:?}",
                    number + 1
                ));
            }
        }
    }
    Ok(findings)
}

/// Lowercase words, splitting `snake_case` and `camelCase`.
fn words(line: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut previous_lower = false;
    for c in line.chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && previous_lower) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().unwrap().extend(c.to_lowercase());
        }
        previous_lower = c.is_lowercase();
    }
    words.retain(|w| !w.is_empty());
    words
}

/// The first use of each kind of outside access, by name.
fn capabilities(tokens: &[(String, usize)]) -> BTreeMap<&'static str, (String, usize)> {
    let mut found = BTreeMap::new();
    for (token, line) in tokens {
        for (kind, names) in CAPABILITIES {
            if names.contains(&token.as_str()) {
                found.entry(*kind).or_insert((token.clone(), *line));
            }
        }
    }
    found
}

/// Every token with its line. Comments are dropped and strings stay whole, so
/// neither can trigger or hide a finding.
fn tokens(file: &Path) -> Result<Vec<(String, usize)>> {
    fn walk(stream: TokenStream, out: &mut Vec<(String, usize)>) {
        for tree in stream {
            let line = tree.span().start().line;
            match tree {
                TokenTree::Group(group) => {
                    let (open, close) = match group.delimiter() {
                        proc_macro2::Delimiter::Parenthesis => ("(", ")"),
                        proc_macro2::Delimiter::Brace => ("{", "}"),
                        proc_macro2::Delimiter::Bracket => ("[", "]"),
                        proc_macro2::Delimiter::None => ("", ""),
                    };
                    out.push((open.to_owned(), line));
                    walk(group.stream(), out);
                    out.push((close.to_owned(), line));
                }
                // `r#std` is the same name as `std`.
                TokenTree::Ident(ident) => {
                    out.push((ident.to_string().trim_start_matches("r#").to_owned(), line));
                }
                other => out.push((other.to_string(), line)),
            }
        }
    }
    let stream: TokenStream = read(file)?
        .parse()
        .map_err(|e| format!("cannot read {} as Rust: {e}", file.display()))?;
    let mut out = Vec::new();
    walk(stream, &mut out);
    Ok(out)
}

struct Approved(BTreeMap<(String, String), BTreeSet<String>>);

impl Approved {
    fn load(file: &Path) -> Result<Self> {
        let json: Value = serde_json::from_str(&read(file)?)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let entries = json
            .as_array()
            .ok_or("core-dependencies.json must be a list")?;
        let mut approved = BTreeMap::new();
        for entry in entries {
            let (name, version) = (text(entry, "name"), text(entry, "version"));
            if [name, version, text(entry, "reason")].contains(&"") {
                return Err("core-dependencies.json: name, version and reason are required".into());
            }
            let accepted = list(entry, "accepted").iter().filter_map(Value::as_str);
            approved.insert(
                (name.to_owned(), version.to_owned()),
                accepted.map(str::to_owned).collect(),
            );
        }
        Ok(Self(approved))
    }
}

struct Metadata(Value);

impl Metadata {
    fn load(root: &Path) -> Result<Self> {
        let output = Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()))
            .args(["metadata", "--format-version=1", "--all-features"])
            .current_dir(root)
            .output()
            .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        serde_json::from_slice(&output.stdout)
            .map(Self)
            .map_err(|e| format!("cannot read cargo metadata: {e}"))
    }

    fn package(&self, id: &str) -> &Value {
        list(&self.0, "packages")
            .iter()
            .find(|p| p["id"] == id)
            .unwrap_or(&Value::Null)
    }

    fn members(&self) -> Vec<&Value> {
        list(&self.0, "workspace_members")
            .iter()
            .filter_map(Value::as_str)
            .map(|id| self.package(id))
            .collect()
    }

    /// Everything reachable through normal dependencies, on every platform.
    /// This includes macros and what they depend on, because the code they
    /// write becomes part of the core. Build and test dependencies are left out.
    fn runtime_dependencies(&self, start: &str) -> Vec<&Value> {
        let nodes = list(&self.0["resolve"], "nodes");
        let mut seen = BTreeSet::new();
        let mut waiting = vec![start];
        while let Some(id) = waiting.pop() {
            for node in nodes.iter().filter(|n| n["id"] == id) {
                for dep in list(node, "deps") {
                    let runtime = list(dep, "dep_kinds").iter().any(|k| k["kind"].is_null());
                    let id = text(dep, "pkg");
                    if runtime && seen.insert(id) {
                        waiting.push(id);
                    }
                }
            }
        }
        seen.into_iter().map(|id| self.package(id)).collect()
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn read(file: &Path) -> Result<String> {
    std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))
}

fn rust_files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut files = files(folder)?;
    files.retain(|f| f.extension().is_some_and(|e| e == "rs"));
    Ok(files)
}

fn files(folder: &Path) -> Result<Vec<PathBuf>> {
    let error = |e| format!("cannot read {}: {e}", folder.display());
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(error)? {
        let path = entry.map_err(error)?.path();
        if path.is_dir() {
            found.extend(files(&path)?);
        } else {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}
