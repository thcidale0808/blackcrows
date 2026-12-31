# BlackCrows

BlackCrows is a Rust library for running work through states that you define.
You describe the states and who may move work between them. An engine saves every
change, and an event backend you choose carries the work to agents or functions
on any machine.

## What works today

This repository is at the foundation stage. **There is nothing to use yet.**

| Part | Status |
| --- | --- |
| Rust workspace with `blackcrows-core` and `blackcrows-engine` | Builds. Both crates are empty apart from a version constant. |
| Checks that protect the design and keep private data out | Working, on macOS and Linux |
| Definitions, decisions, storage, events, workers, Python package, command line | Not built |

No package has been published. [docs/architecture.md](docs/architecture.md)
describes the approved design, most of which is still to be built.

## Build and test

You need Rust 1.100 or later. From a fresh clone:

```sh
cargo test --workspace --locked
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the other checks.

## Licence

[Apache-2.0](LICENSE)
