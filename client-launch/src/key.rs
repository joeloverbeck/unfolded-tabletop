//! Digests, and random keys from the system.

use crate::refusal::{Doing, Refusal};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

/// The SHA-256 of `bytes`, in hex.
pub fn digest(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// `N` random bytes from the system, in hex.
pub fn fresh<const N: usize>() -> Result<String, Refusal> {
    let source = Path::new("/dev/urandom");
    let mut random = [0u8; N];
    std::fs::File::open(source)
        .and_then(|mut file| file.read_exact(&mut random))
        .map_err(Refusal::file(Doing::Read, source))?;
    Ok(hex(&random))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
