//! DEC-02 regression (own `main`, see Cargo.toml): a bit-flipped AVIF made rav1d panic
//! inside its C API, which used to abort the whole process. Now it is an error, the process
//! lives on, and AVIF keeps working.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code: a panic or a message is the test result"
)]

use std::path::PathBuf;

use kinora_decode::{DecodeError, Format, Request, decode};

fn qa_fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test_data/images/qa")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn main() {
    let bytes = qa_fixture("avif-bitflip-rav1d-panic.avif");
    for _ in 0..3 {
        let err = decode(&Request::new(&bytes)).unwrap_err();
        assert!(
            matches!(err, DecodeError::Panicked | DecodeError::Corrupt(_)),
            "{err:?}"
        );
    }
    let d = decode(&Request::new(&qa_fixture("avif-irot1.avif"))).unwrap();
    assert_eq!(d.format, Format::Avif);
    println!("guard_abort: ok (process survived 3 rav1d panics)");
    // Skip normal shutdown: nothing may touch the panic hook now (see guard.rs).
    std::process::exit(0);
}
