//! UUIDv5 (RFC 9562 §5.5): the SHA-1 of a namespace and a name, with the
//! version and variant bits set.
//!
//! The values are those of `uuid`'s `Uuid::new_v5`. The SHA-1 is the `sha1`
//! crate's, which uses the CPU's SHA instructions where it has them: every
//! derived node and relation id is one of these, and `uuid`'s portable SHA-1
//! was 13 to 17% of compiling a large page.

use sha1::{Digest, Sha1};
use uuid::{Builder, Uuid};

/// The UUIDv5 of `name` in `namespace`, as `Uuid::new_v5` makes it.
#[must_use]
pub fn uuid_v5(namespace: &Uuid, name: &[u8]) -> Uuid {
    let mut hasher = Sha1::new();
    hasher.update(namespace.as_bytes());
    hasher.update(name);
    let digest = hasher.finalize();
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    Builder::from_sha1_bytes(bytes).into_uuid()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_rfc_example_gives_its_uuid() {
        // RFC 9562 appendix A.4: "www.example.com" in the DNS namespace.
        let id = uuid_v5(&Uuid::NAMESPACE_DNS, b"www.example.com");
        assert_eq!(id.to_string(), "2ed6657d-e927-568b-95e1-2665a8aea6a2");
        assert_eq!(id.get_version_num(), 5);
    }

    #[test]
    fn names_across_a_sha1_block_boundary_match_uuid() {
        for length in 0..200 {
            let name: Vec<u8> = (0..length)
                .map(|at: usize| (at * 7 + 3).to_le_bytes()[0])
                .collect();
            for namespace in [
                Uuid::NAMESPACE_URL,
                Uuid::NAMESPACE_OID,
                Uuid::NAMESPACE_DNS,
            ] {
                assert_eq!(
                    uuid_v5(&namespace, &name),
                    Uuid::new_v5(&namespace, &name),
                    "length {length}"
                );
            }
        }
    }

    proptest! {
        #[test]
        fn any_namespace_and_name_match_uuid(
            namespace in any::<[u8; 16]>(),
            name in proptest::collection::vec(any::<u8>(), 0..300),
        ) {
            let namespace = Uuid::from_bytes(namespace);
            prop_assert_eq!(uuid_v5(&namespace, &name), Uuid::new_v5(&namespace, &name));
        }
    }
}
