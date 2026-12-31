//! Checks that protect the boundaries of this repository.
//!
//! Run from the repository root with `cargo repo-check <check>`.

mod public;
mod workspace;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// What a check found. Empty means it passed.
type Findings = Vec<String>;
type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "usage: cargo repo-check <check>
  layout                 the crates, their direction and the minimum Rust version
  core                   blackcrows-core makes no outside calls
  terms                  both crates stay free of software-delivery terms
  home-paths             no absolute home-folder path, in files or history
  private-names <file>   no name listed in <file>, which must be outside the repository";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = Path::new(".");
    let result = match args[..] {
        ["layout"] => workspace::layout(root),
        ["core"] => workspace::core(root),
        ["terms"] => workspace::terms(root),
        ["home-paths"] => public::home_paths(root),
        ["private-names", file] => public::private_names(root, &PathBuf::from(file)),
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(findings) if findings.is_empty() => {
            println!("{}: passed", args[0]);
            ExitCode::SUCCESS
        }
        Ok(findings) => {
            for finding in &findings {
                eprintln!("{finding}");
            }
            eprintln!("{}: {} problem(s)", args[0], findings.len());
            ExitCode::FAILURE
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}
