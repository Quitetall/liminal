//! Dates in BibTeX fields as CSL dates: `year`, `month` and `day`, or a
//! biblatex `date` such as `2019-05-06` or the range `2018-04/2019-02`.

use serde_json::{Value, json};

/// The CSL date of biblatex's `date`, a date or a range of two; with no
/// parts if it is not one.
pub(crate) fn iso(text: &str) -> Value {
    let parts: Option<Vec<Vec<i64>>> = text.split('/').map(|one| parts(one.trim())).collect();
    json!({ "date-parts": parts.unwrap_or_default() })
}

/// The parts of one ISO date, `YYYY`, `YYYY-MM` or `YYYY-MM-DD`.
fn parts(text: &str) -> Option<Vec<i64>> {
    let mut parts = Vec::new();
    for (at, part) in text.split('-').enumerate() {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) || at > 2 {
            return None;
        }
        parts.push(part.parse().ok()?);
    }
    Some(parts)
}

/// The CSL date of `year`, `month` and `day`: the year's digits, and the
/// month and day when they are given and read. A year that is not a
/// number gives a date with no parts.
pub(crate) fn year_month_day(year: &str, month: Option<&str>, day: Option<&str>) -> Value {
    let year = year.trim();
    if year.is_empty() || !year.bytes().all(|b| b.is_ascii_digit()) {
        return json!({ "date-parts": [] });
    }
    let Ok(year) = year.parse::<i64>() else {
        return json!({ "date-parts": [] });
    };
    let mut parts = vec![year];
    if let Some(month) = month.and_then(month_number) {
        parts.push(month);
        if let Some(day) = day.and_then(|day| day.trim().parse::<i64>().ok())
            && (1..=31).contains(&day)
        {
            parts.push(day);
        }
    }
    json!({ "date-parts": [parts] })
}

/// The month `text` names: its number, or its English name or the first
/// three letters of it, in any case.
fn month_number(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let text = text.trim();
    if let Ok(number) = text.parse::<i64>() {
        return (1..=12).contains(&number).then_some(number);
    }
    let lower = text.to_lowercase();
    if lower.len() < 3 {
        return None;
    }
    MONTHS
        .iter()
        .zip(1..)
        .find(|(name, _)| name.starts_with(&lower) || **name == lower)
        .map(|(_, number)| number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates_and_ranges() {
        assert_eq!(iso("2019-05-06"), json!({"date-parts": [[2019, 5, 6]]}));
        assert_eq!(
            iso("2018-04/2019-02"),
            json!({"date-parts": [[2018, 4], [2019, 2]]})
        );
        assert_eq!(iso("spring"), json!({"date-parts": []}));
    }

    #[test]
    fn years_with_months() {
        assert_eq!(
            year_month_day("2020", Some("March"), None),
            json!({"date-parts": [[2020, 3]]})
        );
        assert_eq!(
            year_month_day("2020", Some("jul"), Some("4")),
            json!({"date-parts": [[2020, 7, 4]]})
        );
        assert_eq!(
            year_month_day("2015", Some("12"), None),
            json!({"date-parts": [[2015, 12]]})
        );
        assert_eq!(
            year_month_day("1984a", None, None),
            json!({"date-parts": []})
        );
    }
}
