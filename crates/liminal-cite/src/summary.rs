//! A CSL item in a few words, to show a work by: its title, and who made
//! it and when.

use serde_json::Value;

/// What a work is, as plain text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    /// Its title, without markup.
    pub title: Option<String>,
    /// Who made it and when: `Donald E. Knuth, 1984`.
    pub byline: Option<String>,
}

/// The summary of the CSL item `csl`.
#[must_use]
pub fn summary(csl: &Value) -> Summary {
    let title = csl
        .get("title")
        .and_then(Value::as_str)
        .map(unmarked)
        .filter(|title| !title.is_empty());
    let names = ["author", "editor"]
        .into_iter()
        .find_map(|role| csl.get(role).and_then(Value::as_array))
        .map(|names| listed(&names.iter().filter_map(name).collect::<Vec<_>>()))
        .filter(|names| !names.is_empty());
    let year = csl.get("issued").and_then(year);
    let byline = match (names, year) {
        (Some(names), Some(year)) => Some(format!("{names}, {year}")),
        (names, year) => names.or(year),
    };
    Summary { title, byline }
}

/// `names` as a list: `A`, `A and B`, `A, B and C`.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// A CSL name as it is said: `Ludwig van Beethoven`, `John Smith, Jr.`.
fn name(name: &Value) -> Option<String> {
    let part = |key: &str| {
        name.get(key)
            .and_then(Value::as_str)
            .filter(|part| !part.is_empty())
    };
    if let Some(literal) = part("literal") {
        return Some(unmarked(literal));
    }
    let said: Vec<&str> = [
        "given",
        "dropping-particle",
        "non-dropping-particle",
        "family",
    ]
    .into_iter()
    .filter_map(part)
    .collect();
    if said.is_empty() {
        return None;
    }
    let mut out = unmarked(&said.join(" "));
    if let Some(suffix) = part("suffix") {
        out.push_str(", ");
        out.push_str(&unmarked(suffix));
    }
    Some(out)
}

/// The year of a CSL date: its first part, or its literal or raw text.
fn year(date: &Value) -> Option<String> {
    if let Some(year) = date
        .get("date-parts")
        .and_then(Value::as_array)
        .and_then(|parts| parts.first())
        .and_then(Value::as_array)
        .and_then(|parts| parts.first())
    {
        return match year {
            Value::Number(year) => Some(year.to_string()),
            Value::String(year) if !year.is_empty() => Some(year.clone()),
            _ => None,
        };
    }
    ["literal", "raw"]
        .into_iter()
        .find_map(|key| date.get(key).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// `text` without the tags CSL-JSON marks text up with.
fn unmarked(text: &str) -> String {
    const TAGS: [&str; 12] = [
        "<i>",
        "</i>",
        "<b>",
        "</b>",
        "<sup>",
        "</sup>",
        "<sub>",
        "</sub>",
        "<span class=\"nocase\">",
        "<span style=\"font-variant:small-caps;\">",
        "<span style=\"font-variant: small-caps;\">",
        "</span>",
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'scan: while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        for tag in TAGS {
            if let Some(after) = rest[at..].strip_prefix(tag) {
                rest = after;
                continue 'scan;
            }
        }
        out.push('<');
        rest = &rest[at + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn titles_names_and_years() {
        let csl = json!({
            "title": "A <i>study</i> of a < b",
            "author": [
                {"given": "Ludwig", "dropping-particle": "van", "family": "Beethoven"},
                {"family": "Smith", "given": "John", "suffix": "Jr."},
                {"literal": "Acme"},
            ],
            "issued": {"date-parts": [[1984, 3]]},
        });
        assert_eq!(
            summary(&csl),
            Summary {
                title: Some("A study of a < b".to_owned()),
                byline: Some("Ludwig van Beethoven, John Smith, Jr. and Acme, 1984".to_owned()),
            }
        );
        let csl = json!({"editor": [{"family": "E"}], "issued": {"literal": "n.d."}});
        assert_eq!(summary(&csl).byline.as_deref(), Some("E, n.d."));
        assert_eq!(summary(&json!({})), Summary::default());
    }
}
