# Contributing

## Architecture changes need approval first

[docs/architecture.md](docs/architecture.md) records the approved design. If your
change would alter it, open an issue and get the maintainer's approval **before**
you build it. This covers the 13 choices, the package layout and direction, the
message types and the core's boundary.

## Set up

Install Rust 1.100 or later. With [rustup](https://rustup.rs), the exact minimum
version in `rust-toolchain.toml` is used automatically. Then build and test:

```sh
cargo test --workspace --locked
```

Add tests in the same change as the code they cover.

## Run the checks

CI runs all of these on macOS and Linux for every pull request. Run them from the
root of the repository.

| Check | Command |
| --- | --- |
| Format | `cargo fmt --all --check` |
| Lint | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` |
| Tests | `cargo test --workspace --locked` |
| Crates, their direction and the minimum Rust version | `cargo repo-check layout` |
| The core makes no outside calls | `cargo repo-check core` |
| No software-delivery terms in the crates | `cargo repo-check terms` |
| No absolute home-folder paths | `cargo repo-check home-paths` |
| Known vulnerabilities | `scripts/check-dependencies.sh advisories` |
| Licences and sources | `scripts/check-dependencies.sh licenses` |
| Secrets | `scripts/check-secrets.sh` |

The last three need `scripts/install-tools.sh` once. It downloads pinned versions
of cargo-deny and gitleaks into `target/tools`.

If you change the checks in `tools/checks`, run their tests too. They break a
small stand-in repository in each way and expect the check to fail:

```sh
cargo test --manifest-path tools/checks/Cargo.toml --locked -- --include-ignored
```

## Rules for the core

`blackcrows-core` decides and does nothing else. It uses no database, network,
async runtime or files, and it never reads the clock or makes random values. Pass
times and IDs in as arguments.

The crate is `no_std`, so the compiler refuses most of this. Use `alloc` for
`String`, `Vec` and `BTreeMap`. `cargo repo-check core` closes the ways around it
and checks every runtime dependency, including indirect ones.

To add a runtime dependency to the core, review its source and add an entry to
`tools/checks/core-dependencies.json`. This includes macros and what they depend
on, because the code they write becomes part of the core:

```json
[
  {
    "name": "example",
    "version": "1.2.3",
    "reason": "Why the core needs it, and what you reviewed",
    "accepted": ["network"]
  }
]
```

`accepted` lists the kinds of outside access that the check found in the source
and that you confirmed are harmless, such as an implementation for an address type
that opens no connection. Leave it empty if there are none. A macro, or a package
with a build script, also needs `"generated code"`: confirm that the code it writes
makes no outside calls. A new version needs a new review. Some packages, such as
database drivers and async runtimes, are always refused.

The check reads names in source code. It cannot prove what a dependency does, so
the review matters.

## Keep private data out

This repository is public, and so is its history. Never commit secrets, private
paths or private names. CI scans everything reachable from the commit under test,
so removing a value in a later commit is not enough. Rewrite the commit before you
push it. If a real secret was pushed, revoke it.

You can also check for names that are private to you, such as clients or internal
projects. Keep the list in a file **outside** the repository, one name per line:

```sh
cargo repo-check private-names ~/private-names.txt
```

It checks files, commit messages and history, including names that files used to
have, and ignores case. It reports the line in your list rather than the name. It
refuses a list stored inside the repository. CI does not run this check, because it
has no list.
