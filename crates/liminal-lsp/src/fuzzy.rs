//! Fuzzy matching for workspace symbols, and the closest existing path or
//! anchor to a broken one ([`closest`], shared with the workspace's
//! problems).

pub(crate) use liminal_workspace::near::closest;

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
}
