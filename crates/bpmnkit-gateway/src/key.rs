//! Zeebe key layout: `partitionId << 51 | counter`. Switched to `bpmnkit-c8-types::key` in phase 8.

const PARTITION_SHIFT: u32 = 51;

/// Partition encoded in a key path segment; `None` if the segment is not a number.
pub fn partition_of(key: &str) -> Option<u16> {
    let k: u64 = key.parse().ok()?;
    u16::try_from(k >> PARTITION_SHIFT).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_partition() {
        assert_eq!(partition_of(&((3u64 << 51) + 9).to_string()), Some(3));
        assert_eq!(partition_of("12"), Some(0));
        assert_eq!(partition_of("x"), None);
    }
}
