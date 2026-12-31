//! Checks that keep private data out of a public repository.
//!
//! Both cover the working files and everything reachable from HEAD: file
//! contents, file names and commit messages. Findings say where, never what,
//! so that a log does not repeat the private value.

use crate::{Findings, Result};
use regex::bytes::{Regex, RegexBuilder};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

/// macOS, Linux and Windows home folders, also inside JSON strings and URLs.
const HOME_PATH: &str = r"(?m)(?:^|[^A-Za-z0-9_.\-])\\?/(?:Users|home|root)\\?/[A-Za-z0-9_.]|[A-Za-z]:[\\/]{1,4}[Uu]sers[\\/]{1,4}[A-Za-z0-9_.]";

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
    let mut findings = Findings::new();
    let mut check = |place: &str, name: &[u8], content: &[u8]| {
        for (rule, pattern) in rules {
            // A file name may itself be private, so it is not printed.
            if pattern.is_match(name) {
                findings.push(format!("{place}: {rule}, in the file name"));
            }
            if let Some(hit) = pattern.find(content) {
                let line = content[..hit.end()].iter().filter(|b| **b == b'\n').count() + 1;
                let shown = if pattern.is_match(name) {
                    "".into()
                } else {
                    String::from_utf8_lossy(name)
                };
                findings.push(format!("{place} {shown}:{line}: {rule}"));
            }
        }
    };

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
        let path = root.join(String::from_utf8_lossy(name).as_ref());
        match std::fs::symlink_metadata(&path) {
            // Deleted but not committed yet. History still covers it.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(kind) if kind.is_symlink() => {
                let target = std::fs::read_link(&path).map_err(|e| e.to_string())?;
                check("working copy", name, target.to_string_lossy().as_bytes());
            }
            _ => {
                let content = std::fs::read(&path)
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                check("working copy", name, &content);
            }
        }
    }

    for object in history(root)? {
        let place = format!("history {}", &object.id[..12]);
        match object.kind.as_str() {
            "blob" => check(&place, &object.name, &object.content),
            // Skip the headers, which hold the author, and keep the message.
            "commit" => {
                let message = object.content.windows(2).position(|w| w == b"\n\n");
                check(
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

/// Every object reachable from HEAD. The same content under two names is
/// listed by git once, under the first name.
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
