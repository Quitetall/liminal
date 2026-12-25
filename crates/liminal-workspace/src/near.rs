//! The names closest to one that matches nothing: for the help of a
//! problem, and an editor's fixes.

/// The Levenshtein distance between `a` and `b`, in characters.
#[must_use]
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, &ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if ca == cb {
                diagonal
            } else {
                1 + diagonal.min(above).min(row[j])
            };
            diagonal = above;
        }
    }
    row[b.len()]
}

/// The candidates closest to `wanted`, best first: at most `limit`, each
/// no further than about a third of the longer of the two, and at least 1
/// edit away.
#[must_use]
pub fn closest<'a>(
    wanted: &str,
    candidates: impl IntoIterator<Item = &'a str>,
    limit: usize,
) -> Vec<&'a str> {
    let wanted_len = wanted.chars().count();
    let mut scored: Vec<(usize, &str)> = candidates
        .into_iter()
        .filter(|candidate| *candidate != wanted)
        .filter_map(|candidate| {
            let longest = wanted_len.max(candidate.chars().count());
            let most = (longest / 3).max(2);
            // Cheap bound before the full distance.
            if wanted_len.abs_diff(candidate.chars().count()) > most {
                return None;
            }
            let d = distance(&wanted.to_lowercase(), &candidate.to_lowercase());
            (d <= most).then_some((d, candidate))
        })
        .collect();
    scored.sort_unstable();
    scored.dedup_by(|a, b| a.1 == b.1);
    scored.into_iter().take(limit).map(|(_, c)| c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_and_closest() {
        assert_eq!(distance("kitten", "sitting"), 3);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(
            closest(
                "notes/intro.md",
                ["notes/intor.md", "notes/other.md", "x.md"],
                3
            ),
            ["notes/intor.md"]
        );
        assert_eq!(closest("a.md", ["zzzzzzzz.md"], 3), Vec::<&str>::new());
    }
}
