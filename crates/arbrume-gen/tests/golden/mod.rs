//! Golden files of the snapshot tests.
//!
//! The snapshots hash the exact `f32` bits of plants, which are the same for every thread
//! count and on every platform (see `arbrume_core::math`): one file serves them all.
//!
//! With `ARBRUME_REGOLD=1` a test writes its golden file instead of comparing with it.

use std::path::PathBuf;

/// Compares `got` with the golden file `tests/fixtures/<name>_golden.txt`, or writes that
/// file when `ARBRUME_REGOLD=1`.
pub fn check(name: &str, got: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(format!("{name}_golden.txt"));
    if std::env::var("ARBRUME_REGOLD").as_deref() == Ok("1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&path) else {
        panic!(
            "no golden file {}: run this test with ARBRUME_REGOLD=1 to write it, then commit it",
            path.display()
        );
    };
    assert_eq!(got, want.replace("\r\n", "\n"));
}
