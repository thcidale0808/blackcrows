//! The crate builds and can be used from outside.

#[test]
fn version_matches_the_package() {
    assert_eq!(blackcrows_core::VERSION, env!("CARGO_PKG_VERSION"));
}
