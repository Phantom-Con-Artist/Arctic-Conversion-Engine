use std::collections::HashSet;

/// Validate whether a string satisfies the nbformat 4.5 cell `id` spec:
/// length 1..=64, ASCII alphanumeric, `-`, or `_`.
pub fn is_valid_cell_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Deterministic FNV-1a 64-bit hash used for stable, reproducible cell IDs and content matching.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Generate a deterministic, nbformat 4.5-compliant cell ID from cell index, type, and source,
/// ensuring uniqueness against `used_ids`.
pub fn generate_deterministic_id(
    cell_index: usize,
    cell_type: &str,
    source: &str,
    used_ids: &mut HashSet<String>,
) -> String {
    let mut salt: u32 = 0;
    loop {
        let input = format!("{cell_index}:{cell_type}:{salt}:{source}");
        let hash = fnv1a_64(input.as_bytes());
        let candidate = format!("cell-{:08x}", (hash & 0xffff_ffff) as u32);
        if used_ids.insert(candidate.clone()) {
            return candidate;
        }
        salt = salt.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_nbformat_4_5_ids() {
        assert!(is_valid_cell_id("cell-01ab_CD"));
        assert!(!is_valid_cell_id(""));
        assert!(!is_valid_cell_id("bad id with space"));
        assert!(!is_valid_cell_id(&"a".repeat(65)));
    }

    #[test]
    fn deterministic_ids_are_unique_and_valid() {
        let mut used = HashSet::new();
        let id1 = generate_deterministic_id(0, "code", "x = 1", &mut used);
        let id2 = generate_deterministic_id(0, "code", "x = 1", &mut used);
        assert!(is_valid_cell_id(&id1));
        assert!(is_valid_cell_id(&id2));
        assert_ne!(id1, id2);
    }
}
