//! Zeebe key layout: partition id in the bits above `PARTITION_BITS`, a counter below.

pub const PARTITION_BITS: u32 = 51;
const COUNTER_MASK: i64 = (1 << PARTITION_BITS) - 1;

pub fn encode(partition: u32, counter: u64) -> i64 {
    ((partition as i64) << PARTITION_BITS) | (counter as i64 & COUNTER_MASK)
}

pub fn partition_of(key: i64) -> u32 {
    (key >> PARTITION_BITS) as u32
}

pub fn counter_of(key: i64) -> u64 {
    (key & COUNTER_MASK) as u64
}

/// Partition encoded in a key path segment; `None` if the segment is not a number or the
/// partition does not fit a `u16`.
pub fn partition_of_str(key: &str) -> Option<u16> {
    let k: i64 = key.parse().ok()?;
    u16::try_from(partition_of(k)).ok()
}

/// `#[serde(with = "bpmnkit_c8_types::key::as_string")]` for C8 8.8 string keys.
/// Deserializes from a string or a number.
pub mod as_string {
    use serde::{de, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(key: &i64, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(key)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Num(i64),
            Str(String),
        }
        match Either::deserialize(d)? {
            Either::Num(n) => Ok(n),
            Either::Str(s) => s.parse().map_err(de::Error::custom),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for (p, c) in [(1u32, 1u64), (3, 123_456_789), (7, (1 << 51) - 1)] {
            let k = encode(p, c);
            assert_eq!((partition_of(k), counter_of(k)), (p, c));
        }
    }

    #[test]
    fn decodes_partition_of_a_path_segment() {
        assert_eq!(partition_of_str(&encode(3, 9).to_string()), Some(3));
        assert_eq!(partition_of_str("12"), Some(0));
        assert_eq!(partition_of_str("x"), None);
        assert_eq!(partition_of_str("-1"), None);
    }

    #[test]
    fn partition_one_counter_one() {
        assert_eq!(encode(1, 1), 2251799813685249);
    }

    #[test]
    fn counter_is_masked() {
        assert_eq!(encode(1, 1 << 51), encode(1, 0));
    }

    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct W(#[serde(with = "as_string")] i64);

    #[test]
    fn serde_helper_both_forms() {
        assert_eq!(
            serde_json::to_string(&W(2251799813685249)).unwrap(),
            r#""2251799813685249""#
        );
        assert_eq!(serde_json::from_str::<W>(r#""42""#).unwrap(), W(42));
        assert_eq!(serde_json::from_str::<W>("42").unwrap(), W(42));
        assert!(serde_json::from_str::<W>(r#""x""#).is_err());
    }
}
