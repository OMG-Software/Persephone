//! Where the end-to-end tests of the broker and the core find the media
//! worker. `python tools/dev.py rust` builds it into the Cargo profile
//! directory (for example `.local/build/rust/debug`) before the tests, and
//! `coverage` copies it into the coverage target's profile directory.
//!
//! Cargo puts each test executable below that directory: in `deps/` up to
//! Cargo 1.99 and in `build/<package>/<hash>/out/` from Cargo 1.100. So the
//! nearest directory above the test executable that holds the worker is
//! used. A worker of another profile or target is not above it.

use std::path::PathBuf;

/// The media worker in the profile directory of the running test.
pub fn worker_exe() -> PathBuf {
    let name = format!("persephone-media-worker{}", std::env::consts::EXE_SUFFIX);
    let test = std::env::current_exe().expect("the test executable's path");
    test.ancestors()
        .skip(1)
        .map(|dir| dir.join(&name))
        .find(|path| path.is_file())
        .unwrap_or_else(|| {
            panic!(
                "worker binary missing: no {name} in a directory above {}; build persephone-media-worker first (`python tools/dev.py rust` does)",
                test.display()
            )
        })
}
