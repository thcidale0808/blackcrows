//! The engine is built on the core.

#[test]
fn engine_exposes_the_core_it_was_built_with() {
    assert_eq!(blackcrows_engine::core::VERSION, env!("CARGO_PKG_VERSION"));
}
