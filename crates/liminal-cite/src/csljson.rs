//! CSL-JSON bibliographies: each item, its key, and where it is written.

use std::ops::Range;

use liminal_data::{Kind, Node};
use serde_json::{Map, Value};

use crate::Item;

/// Something that keeps a CSL-JSON bibliography, or an item of it, from
/// being read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    /// Where it is.
    pub range: Range<usize>,
    /// What it is.
    pub message: String,
}

/// The items of the CSL-JSON bibliography `text`: an array of objects,
/// each with an `id`. What is not one is said; text that is not JSON is
/// the JSON reader's to report.
#[must_use]
pub fn items(text: &str) -> (Vec<Item>, Vec<Unread>) {
    let document = liminal_data::parse_json(text);
    let mut items = Vec::new();
    let mut unread = Vec::new();
    let Some(top) = document.nodes.first() else {
        return (items, unread);
    };
    let Kind::Array { .. } = top.kind else {
        unread.push(Unread {
            range: top.span.clone(),
            message: "a CSL-JSON bibliography is an array of items, `[{\"id\": …}, …]`".to_owned(),
        });
        return (items, unread);
    };
    for node in &top.children {
        if node.kind != Kind::Object {
            unread.push(Unread {
                range: node.span.clone(),
                message: "an item of a CSL-JSON bibliography is an object".to_owned(),
            });
            continue;
        }
        let csl = value(node);
        let key = match csl.get("id") {
            Some(Value::String(key)) if !key.is_empty() => key.clone(),
            Some(Value::Number(key)) => key.to_string(),
            _ => {
                unread.push(Unread {
                    range: node.span.clone(),
                    message: "this item has no `id`, the key a citation names it by".to_owned(),
                });
                continue;
            }
        };
        items.push(Item {
            key,
            range: node.span.clone(),
            csl,
        });
    }
    (items, unread)
}

/// The JSON value of `node`. Nesting is the JSON reader's, which bounds
/// it.
fn value(node: &Node) -> Value {
    match &node.kind {
        Kind::Object => {
            let mut map = Map::new();
            for member in &node.children {
                if let Kind::Member { key } = &member.kind {
                    let value = member.children.first().map_or(Value::Null, value);
                    map.insert(key.clone(), value);
                }
            }
            Value::Object(map)
        }
        Kind::Array { .. } => Value::Array(node.children.iter().map(value).collect()),
        Kind::String(text) => Value::String(text.clone()),
        Kind::Number(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        Kind::Bool(value) => Value::Bool(*value),
        Kind::Member { .. } | Kind::Null => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn items_and_where_they_are() {
        let text =
            r#"[{"id": "a", "type": "book", "title": "A"}, {"id": 7}, 3, {"title": "no id"}]"#;
        let (items, unread) = items(text);
        assert_eq!(
            items
                .iter()
                .map(|item| (item.key.as_str(), &text[item.range.clone()]))
                .collect::<Vec<_>>(),
            [
                ("a", r#"{"id": "a", "type": "book", "title": "A"}"#),
                ("7", r#"{"id": 7}"#)
            ]
        );
        assert_eq!(
            items[0].csl,
            json!({"id": "a", "type": "book", "title": "A"})
        );
        assert_eq!(
            unread
                .iter()
                .map(|unread| &text[unread.range.clone()])
                .collect::<Vec<_>>(),
            ["3", r#"{"title": "no id"}"#]
        );
        let (items, unread) = super::items(r#"{"id": "a"}"#);
        assert_eq!(items, [] as [Item; 0]);
        assert_eq!(unread.len(), 1);
    }
}
