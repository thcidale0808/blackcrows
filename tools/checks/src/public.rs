//! Checks that keep private data out of a public repository.
//!
//! Both cover the working files and everything reachable from HEAD: file
//! contents, file names and commit messages. Findings say where, never what,
//! so that a log does not repeat the private value.

use crate::{Findings, Result};
use regex::bytes::{Regex, RegexBuilder};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// macOS, Linux and Windows home folders, also inside JSON strings, `file:`
/// addresses and compiler flags such as `-I`. A folder that is only called
/// `home`, as in `src/home` or a web address, does not match.
const HOME_PATH: &str = r"(?mx)
    (?: ^ | [^A-Za-z0-9_.\-] )
    (?: -{1,2}[A-Za-z]+ | file://[A-Za-z0-9_.\-]+ | /mnt/[a-z] | /var | /System/Volumes/Data )?
    \\?/ (?: Users | home | root ) \\?/ [A-Za-z0-9_.]
    | [A-Za-z]: [\\/]{1,4} [Uu]sers [\\/]{1,4} [A-Za-z0-9_.]";

pub fn home_paths(root: &Path) -> Result<Findings> {
    let pattern = Regex::new(HOME_PATH).expect("valid pattern");
    scan(root, &[("absolute home-folder path".to_owned(), pattern)])
}

/// `file` has one name per line. Blank lines and lines starting with `#` are
/// skipped. Matching ignores case and finds names inside longer words.
pub fn private_names(root: &Path, file: &Path) -> Result<Findings> {
    let real = |p: &Path| {
        p.canonicalize()
            .map_err(|e| format!("cannot open {}: {e}", p.display()))
    };
    let top = git(root, &["rev-parse", "--show-toplevel"])?;
    let top = String::from_utf8_lossy(&top).trim_end().to_owned();
    if real(file)?.starts_with(real(Path::new(&top))?) {
        return Err("the list of private names must be kept outside the repository".into());
    }
    let names = std::fs::read_to_string(file).map_err(|e| format!("cannot read the list: {e}"))?;
    let mut rules = Vec::new();
    for (number, name) in names.lines().map(str::trim).enumerate() {
        if name.is_empty() || name.starts_with('#') {
            continue;
        }
        let pattern = RegexBuilder::new(&regex::escape(name))
            .case_insensitive(true)
            .build()
            .map_err(|_| format!("cannot use the name on line {}", number + 1))?;
        rules.push((
            format!("private name from line {} of the list", number + 1),
            pattern,
        ));
    }
    if rules.is_empty() {
        return Err("the list of private names is empty".into());
    }
    scan(root, &rules)
}

fn scan(root: &Path, rules: &[(String, Regex)]) -> Result<Findings> {
    if git(root, &["rev-parse", "--is-shallow-repository"])? != b"false\n" {
        return Err("the full history is needed: run git fetch --unshallow".into());
    }
    // A file name may itself be private, so a matching one is never printed.
    let check_name = |findings: &mut Findings, place: &str, name: &[u8]| {
        for (rule, _) in rules.iter().filter(|(_, p)| p.is_match(name)) {
            findings.push(format!("{place}: {rule}, in a file name"));
        }
    };
    let check = |findings: &mut Findings, place: &str, name: &[u8], content: &[u8]| {
        let private = rules.iter().any(|(_, p)| p.is_match(name));
        let shown = if private {
            "(name hidden)".into()
        } else {
            String::from_utf8_lossy(name)
        };
        for (rule, pattern) in rules {
            if let Some(hit) = pattern.find(content) {
                let line = content[..hit.end()].iter().filter(|b| **b == b'\n').count() + 1;
                findings.push(format!("{place} {shown}:{line}: {rule}"));
            }
        }
    };
    let mut findings = Findings::new();

    let listed = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    for name in listed.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        check_name(&mut findings, "working copy", name);
        let path = root.join(String::from_utf8_lossy(name).as_ref());
        match std::fs::symlink_metadata(&path) {
            // Deleted but not committed yet. History still covers it.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(kind) if kind.is_symlink() => {
                let target = std::fs::read_link(&path).map_err(|e| e.to_string())?;
                check(
                    &mut findings,
                    "working copy",
                    name,
                    target.to_string_lossy().as_bytes(),
                );
            }
            _ => {
                let content = std::fs::read(&path)
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                check(&mut findings, "working copy", name, &content);
            }
        }
    }

    for (name, commit) in historic_names(root)? {
        check_name(&mut findings, &format!("history {}", &commit[..12]), &name);
    }
    for object in history(root)? {
        let place = format!("history {}", &object.id[..12]);
        match object.kind.as_str() {
            "blob" => check(&mut findings, &place, &object.name, &object.content),
            // Skip the headers, which hold the author, and keep the message.
            "commit" => {
                let message = object.content.windows(2).position(|w| w == b"\n\n");
                check(
                    &mut findings,
                    &place,
                    b"commit message",
                    &object.content[message.unwrap_or(0)..],
                );
            }
            _ => {}
        }
    }
    Ok(findings)
}

struct Object {
    id: String,
    kind: String,
    name: Vec<u8>,
    content: Vec<u8>,
}

/// Every file name that any commit reachable from HEAD added, changed or
/// removed, with the oldest such commit. A renamed file appears under both names.
fn historic_names(root: &Path) -> Result<BTreeMap<Vec<u8>, String>> {
    // -m compares a merge with each parent, which git skips by default.
    let args = [
        "log",
        "-z",
        "-m",
        "--root",
        "--no-renames",
        "--name-only",
        "--format=commit %H",
        "HEAD",
    ];
    let listed = git(root, &args)?;
    let mut names = BTreeMap::new();
    let mut commit = String::new();
    for entry in listed.split(|b| *b == 0) {
        let entry = entry.strip_prefix(b"\n").unwrap_or(entry);
        match entry.strip_prefix(b"commit ") {
            Some(id) if id.len() >= 40 && id.iter().all(u8::is_ascii_hexdigit) => {
                commit = String::from_utf8_lossy(id).into_owned();
            }
            _ if entry.is_empty() => {}
            _ => {
                names.insert(entry.to_vec(), commit.clone());
            }
        }
    }
    Ok(names)
}

/// Every object reachable from HEAD. Git lists content that had two names once,
/// under one of them, so names are checked separately.
fn history(root: &Path) -> Result<Vec<Object>> {
    let listed = git(root, &["rev-list", "--objects", "HEAD"])?;
    let entries: Vec<(String, Vec<u8>)> = listed
        .split(|b| *b == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            let end = line.iter().position(|b| *b == b' ').unwrap_or(line.len());
            let name = line.get(end + 1..).unwrap_or_default().to_vec();
            (String::from_utf8_lossy(&line[..end]).into_owned(), name)
        })
        .collect();

    let error = |e: std::io::Error| format!("cannot read history: {e}");
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let mut input = child.stdin.take().expect("piped");
    let mut output = BufReader::new(child.stdout.take().expect("piped"));
    let mut objects = Vec::new();
    for (id, name) in entries {
        writeln!(input, "{id}").map_err(error)?;
        let mut header = String::new();
        output.read_line(&mut header).map_err(error)?;
        let fields: Vec<&str> = header.split_whitespace().collect();
        let [_, kind, size] = fields[..] else {
            return Err(format!("cannot read object {id}"));
        };
        let size: usize = size
            .parse()
            .map_err(|_| format!("cannot read object {id}"))?;
        let mut content = vec![0; size + 1]; // git adds a newline
        output.read_exact(&mut content).map_err(error)?;
        content.pop();
        objects.push(Object {
            id,
            kind: kind.to_owned(),
            name,
            content,
        });
    }
    drop(input);
    child.wait().map_err(error)?;
    Ok(objects)
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(output.stdout)
}
