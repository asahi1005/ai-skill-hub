use sha1::{Digest, Sha1};
use sha2::Sha256;

/// Compare raw content with the blob ID supplied by the GitHub tree API.
pub(crate) fn matches_blob(expected: &str, bytes: &[u8]) -> bool {
    let header = format!("blob {}\0", bytes.len());
    match expected.len() {
        40 => matches_digest::<Sha1>(expected, header.as_bytes(), bytes),
        64 => matches_digest::<Sha256>(expected, header.as_bytes(), bytes),
        _ => false,
    }
}

fn matches_digest<D: Digest>(expected: &str, header: &[u8], bytes: &[u8]) -> bool {
    let mut digest = D::new();
    digest.update(header);
    digest.update(bytes);
    let actual = digest.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    expected.bytes().eq(actual
        .iter()
        .flat_map(|byte| [HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_published_git_blob_format_for_both_object_id_lengths() {
        assert!(matches_blob(
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391",
            b""
        ));
        assert!(matches_blob(
            "da2c6102349204c720c35f87d0b21f71d3acd090359dbb3f35c238e0d6af0bf6",
            &[0, 255, 1],
        ));
        assert!(!matches_blob(
            "da2c6102349204c720c35f87d0b21f71d3acd090359dbb3f35c238e0d6af0bf6",
            &[0, 255, 2],
        ));
    }
}
