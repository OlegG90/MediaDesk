//! A file's identity: size + a hash of its start, so identity survives a move
//! or a rename and stays cheap to compute.

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// How much of the file's start is hashed; enough to tell files apart cheaply.
const HEAD_LEN: u64 = 64 * 1024;

/// Identifies a file by content (size + hash of its head).
pub fn of(path: &Path) -> io::Result<String> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut head = Vec::new();
    file.take(HEAD_LEN).read_to_end(&mut head)?;
    let hash = Sha256::digest(&head);
    let hex: String = hash[..12].iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!("{size:x}-{hex}"))
}

#[cfg(test)]
mod tests {
    use super::of;
    use std::fs;

    #[test]
    fn same_content_same_fingerprint_regardless_of_name() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.epub");
        let b = dir.path().join("b.epub");
        fs::write(&a, b"book").unwrap();
        fs::write(&b, b"book").unwrap();
        assert_eq!(of(&a).unwrap(), of(&b).unwrap());
    }

    #[test]
    fn different_content_different_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.epub");
        let b = dir.path().join("b.epub");
        fs::write(&a, b"one").unwrap();
        fs::write(&b, b"two").unwrap();
        assert_ne!(of(&a).unwrap(), of(&b).unwrap());
    }
}
