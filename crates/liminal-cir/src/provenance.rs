//! [`ProvenanceMap`]: the provenance of every subject of a graph, held
//! compactly.

use std::collections::HashMap;

use liminal_id::{ContentHash, IdentityGrade, NodeId, SourceId};
use liminal_source::SourceRange;

use crate::{ProvenanceSubject, SourceProvenance};

/// Where one subject comes from, with its source and content hash given by
/// their index in [`ProvenanceMap::origins`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Located {
    origin: u32,
    range: SourceRange,
    identity_grade: IdentityGrade,
}

/// The provenance of each subject of a graph, by subject, as a map from
/// [`ProvenanceSubject`] to [`SourceProvenance`] sorted by subject.
///
/// Every subject of a document has the same source and content hash, so
/// each distinct pair of them is held once and each subject keeps only its
/// range, its identity grade and the index of its pair: about a third of
/// the memory of a map of whole [`SourceProvenance`] values.
#[derive(Debug, Clone, Default)]
pub struct ProvenanceMap {
    /// Each distinct `(source, content hash)`, in the order first seen.
    origins: Vec<(SourceId, ContentHash)>,
    /// The entries, sorted by subject, one per subject.
    entries: Vec<(ProvenanceSubject, Located)>,
}

impl ProvenanceMap {
    /// An empty map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many subjects have provenance.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no subject has provenance.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn find(&self, subject: &ProvenanceSubject) -> Result<usize, usize> {
        self.entries.binary_search_by(|(have, _)| have.cmp(subject))
    }

    fn whole(&self, located: Located) -> SourceProvenance {
        let (source, content_hash) = self.origins[located.origin as usize];
        SourceProvenance {
            source,
            content_hash,
            range: located.range,
            identity_grade: located.identity_grade,
        }
    }

    /// The provenance of `subject`.
    #[must_use]
    pub fn get(&self, subject: &ProvenanceSubject) -> Option<SourceProvenance> {
        let at = self.find(subject).ok()?;
        Some(self.whole(self.entries[at].1))
    }

    /// The index of the entry of `subject`, for [`ProvenanceMap::at`].
    pub(crate) fn index_of(&self, subject: &ProvenanceSubject) -> Option<u32> {
        self.find(subject)
            .ok()
            .and_then(|at| u32::try_from(at).ok())
    }

    /// The provenance of entry `index`, as [`ProvenanceMap::index_of`] or
    /// [`ProvenanceMap::node_entries`] gives it.
    pub(crate) fn at(&self, index: u32) -> Option<SourceProvenance> {
        let (_, located) = self.entries.get(index as usize)?;
        Some(self.whole(*located))
    }

    /// The entries of nodes, by node id, each with its index: the first of
    /// the entries, which are sorted by subject, nodes before relations.
    pub(crate) fn node_entries(&self) -> impl Iterator<Item = (NodeId, u32)> + '_ {
        self.entries
            .iter()
            .map_while(|(subject, _)| match subject {
                ProvenanceSubject::Node(id) => Some(*id),
                ProvenanceSubject::Relation(_) => None,
            })
            .zip(0_u32..)
    }

    /// Whether `subject` has provenance.
    #[must_use]
    pub fn contains_key(&self, subject: &ProvenanceSubject) -> bool {
        self.find(subject).is_ok()
    }

    /// The index of `(source, content_hash)` in `origins`, added if new.
    /// Looks from the end, where the last subjects added found theirs.
    fn origin(&mut self, source: SourceId, content_hash: ContentHash) -> u32 {
        let at = self
            .origins
            .iter()
            .rposition(|&origin| origin == (source, content_hash))
            .unwrap_or_else(|| {
                self.origins.push((source, content_hash));
                self.origins.len() - 1
            });
        u32::try_from(at).expect("fewer than 2^32 sources")
    }

    /// Give `subject` this provenance, returning what it had before.
    /// Each call moves the entries after it; to add many, use
    /// [`Extend::extend`].
    pub fn insert(
        &mut self,
        subject: ProvenanceSubject,
        provenance: SourceProvenance,
    ) -> Option<SourceProvenance> {
        let located = Located {
            origin: self.origin(provenance.source, provenance.content_hash),
            range: provenance.range,
            identity_grade: provenance.identity_grade,
        };
        match self.find(&subject) {
            Ok(at) => {
                let before = self.whole(self.entries[at].1);
                self.entries[at].1 = located;
                Some(before)
            }
            Err(at) => {
                self.entries.insert(at, (subject, located));
                None
            }
        }
    }

    /// Every subject and its provenance, in subject order.
    pub fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = (ProvenanceSubject, SourceProvenance)> + ExactSizeIterator + '_
    {
        self.entries
            .iter()
            .map(|&(subject, located)| (subject, self.whole(located)))
    }

    /// Every subject with provenance, in order.
    pub fn keys(
        &self,
    ) -> impl DoubleEndedIterator<Item = ProvenanceSubject> + ExactSizeIterator + '_ {
        self.entries.iter().map(|&(subject, _)| subject)
    }
}

/// Entries added in any order, then sorted once: a [`ProvenanceMap`] built
/// from many entries without a search for each.
#[derive(Debug, Default)]
pub(crate) struct ProvenanceBuilder {
    map: ProvenanceMap,
    codes: HashMap<(SourceId, ContentHash), u32>,
}

impl ProvenanceBuilder {
    /// A builder with room for `capacity` entries.
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        let mut builder = Self::default();
        builder.map.entries.reserve_exact(capacity);
        builder
    }

    /// Add an entry. Of two for one subject, the one added later is kept.
    /// Returns its index, for [`ProvenanceBuilder::source_at`].
    pub(crate) fn push(
        &mut self,
        subject: ProvenanceSubject,
        provenance: SourceProvenance,
    ) -> usize {
        let key = (provenance.source, provenance.content_hash);
        let origins = &mut self.map.origins;
        let origin = *self.codes.entry(key).or_insert_with(|| {
            origins.push(key);
            u32::try_from(origins.len() - 1).expect("fewer than 2^32 sources")
        });
        self.map.entries.push((
            subject,
            Located {
                origin,
                range: provenance.range,
                identity_grade: provenance.identity_grade,
            },
        ));
        self.map.entries.len() - 1
    }

    /// The source of the entry at `index`, as [`ProvenanceBuilder::push`]
    /// returned it.
    pub(crate) fn source_at(&self, index: usize) -> Option<SourceId> {
        let (_, located) = self.map.entries.get(index)?;
        Some(self.map.origins[located.origin as usize].0)
    }

    /// The map, sorted by subject, with the last entry for each subject.
    pub(crate) fn finish(self) -> ProvenanceMap {
        let mut map = self.map;
        // A stable sort keeps entries for one subject in the order added;
        // the last of each run is kept.
        crate::sort_moving_once(&mut map.entries, |&(subject, _)| subject);
        let mut kept: Vec<(ProvenanceSubject, Located)> = Vec::new();
        let sorted = std::mem::take(&mut map.entries);
        if sorted.windows(2).all(|pair| pair[0].0 != pair[1].0) {
            map.entries = sorted;
        } else {
            for entry in sorted {
                match kept.last_mut() {
                    Some(last) if last.0 == entry.0 => *last = entry,
                    _ => kept.push(entry),
                }
            }
            map.entries = kept;
        }
        map.entries.shrink_to_fit();
        map
    }
}

impl From<ProvenanceMap> for ProvenanceBuilder {
    fn from(map: ProvenanceMap) -> Self {
        let codes = map
            .origins
            .iter()
            .enumerate()
            .map(|(at, &origin)| (origin, u32::try_from(at).expect("fewer than 2^32 sources")))
            .collect();
        Self { map, codes }
    }
}

impl PartialEq for ProvenanceMap {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

impl Eq for ProvenanceMap {}

impl FromIterator<(ProvenanceSubject, SourceProvenance)> for ProvenanceMap {
    /// Of two entries for one subject, the later is kept, as in a map.
    fn from_iter<I: IntoIterator<Item = (ProvenanceSubject, SourceProvenance)>>(iter: I) -> Self {
        let mut builder = ProvenanceBuilder::default();
        for (subject, provenance) in iter {
            builder.push(subject, provenance);
        }
        builder.finish()
    }
}

impl Extend<(ProvenanceSubject, SourceProvenance)> for ProvenanceMap {
    /// Of two entries for one subject, the later is kept, as in a map.
    fn extend<I: IntoIterator<Item = (ProvenanceSubject, SourceProvenance)>>(&mut self, iter: I) {
        let mut builder = ProvenanceBuilder::from(std::mem::take(self));
        for (subject, provenance) in iter {
            builder.push(subject, provenance);
        }
        *self = builder.finish();
    }
}

impl IntoIterator for ProvenanceMap {
    type Item = (ProvenanceSubject, SourceProvenance);
    type IntoIter = std::vec::IntoIter<Self::Item>;

    /// Every subject and its provenance, in subject order.
    fn into_iter(self) -> Self::IntoIter {
        self.iter().collect::<Vec<_>>().into_iter()
    }
}

impl<'m> IntoIterator for &'m ProvenanceMap {
    type Item = (ProvenanceSubject, SourceProvenance);
    type IntoIter = Box<dyn ExactSizeIterator<Item = Self::Item> + 'm>;

    /// Every subject and its provenance, in subject order.
    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use liminal_id::NodeId;
    use uuid::Uuid;

    use super::*;

    fn at(source: &str, start: u64) -> SourceProvenance {
        SourceProvenance {
            source: SourceId::from_name(source),
            content_hash: ContentHash::of(source.as_bytes()),
            range: SourceRange {
                start,
                end: start + 1,
            },
            identity_grade: IdentityGrade::Anchored,
        }
    }

    fn node(n: u128) -> ProvenanceSubject {
        ProvenanceSubject::Node(NodeId::from_uuid(Uuid::from_u128(n)))
    }

    #[test]
    fn acts_as_a_map_sorted_by_subject_where_the_later_entry_wins() {
        let entries = [
            (node(3), at("a.md", 3)),
            (node(1), at("b.md", 1)),
            (node(2), at("a.md", 2)),
            (node(1), at("a.md", 9)),
        ];
        let map: ProvenanceMap = entries.into_iter().collect();
        let expected: BTreeMap<_, _> = entries.into_iter().collect();
        assert_eq!(
            map.iter().collect::<Vec<_>>(),
            expected.clone().into_iter().collect::<Vec<_>>()
        );
        assert_eq!(map.len(), 3);
        assert_eq!(map.get(&node(1)), Some(at("a.md", 9)));
        assert_eq!(map.get(&node(4)), None);

        let mut inserted = ProvenanceMap::new();
        for (subject, provenance) in entries {
            inserted.insert(subject, provenance);
        }
        assert_eq!(inserted, map);

        let mut extended: ProvenanceMap = entries[..2].iter().copied().collect();
        extended.extend(entries[2..].iter().copied());
        assert_eq!(extended, map);
        assert_eq!(extended.insert(node(2), at("c.md", 5)), Some(at("a.md", 2)));
        assert_ne!(extended, map);
    }
}
