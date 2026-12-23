//! Fuzzy matching for workspace symbols, and edit distance for the closest
//! existing path or anchor to a broken one.

/// How well `query` matches `candidate`, higher is better, or `None` if
/// the characters of `query` are not all in `candidate` in order. Case is
/// ignored. A match at the start, at the start of a word and in a run of
/// characters scores more; a longer candidate scores a little less.
pub(crate) fn score(query: &str, candidate: &str) -> Option<i64> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if query.is_empty() {
        return Some(0);
    }
    let mut total = 0i64;
    let mut wanted = query.iter().peekable();
    let mut previous: Option<char> = None;
    let mut run = 0i64;
    for (index, c) in candidate.chars().enumerate() {
        let Some(&&next) = wanted.peek() else {
            break;
        };
        let lower = c.to_lowercase().next().unwrap_or(c);
        if lower == next {
            wanted.next();
            let mut points = 1;
            if index == 0 {
                points += 8;
            } else if previous.is_some_and(|p| !p.is_alphanumeric())
                || (c.is_uppercase() && previous.is_some_and(char::is_lowercase))
            {
                points += 6;
            }
            run += 1;
            points += 3 * (run - 1);
            total += points;
        } else {
            run = 0;
        }
        previous = Some(c);
    }
    if wanted.peek().is_some() {
        return None;
    }
    let length = i64::try_from(candidate.chars().count()).unwrap_or(i64::MAX);
    Some(total * 16 - length)
}

/// The Levenshtein distance between `a` and `b`, in characters.
pub(crate) fn distance(a: &str, b: &str) -> usize {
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
pub(crate) fn closest<'a>(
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
    fn subsequences_match_and_word_starts_score_more() {
        assert!(score("gs", "Getting started").is_some());
        assert!(score("xyz", "Getting started").is_none());
        assert!(score("gs", "Getting started") > score("gs", "ages"));
        assert!(score("intro", "Introduction") > score("intro", "An introduction to it all"));
        assert_eq!(score("", "anything"), Some(0));
    }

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
