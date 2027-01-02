//! Shared desktop/service format for non-secret profile preferences.
//! The desktop serializes writers and atomically publishes the returned text.
use serde::Serialize;
use serde_json::Value;
use toml_edit::{DocumentMut, Item, Table, ser::ValueSerializer};

pub const MAX_BYTES: usize = 256 * 1024;

pub fn parse(source: &str) -> Option<Value> {
    if source.len() > MAX_BYTES {
        return None;
    }
    toml_edit::de::from_str(source).ok()
}

/// Change only the supplied keys. Keep comments and unrelated manual edits,
/// including preferences changed by another window since this one opened.
pub fn patch(source: &str, changes: &Value) -> Option<String> {
    if source.len() > MAX_BYTES {
        return None;
    }
    let mut doc = source.parse::<DocumentMut>().ok()?;
    for (group, values) in changes.as_object()? {
        let table = doc
            .entry(group)
            .or_insert_with(|| Item::Table(Table::new()))
            .as_table_like_mut()?;
        for (key, value) in values.as_object()? {
            let mut next = value.serialize(ValueSerializer::new()).ok()?;
            if let Some(old) = table.get(key).and_then(Item::as_value) {
                *next.decor_mut() = old.decor().clone();
            }
            table.insert(key, Item::Value(next));
        }
    }
    let output = doc.to_string();
    (output.len() <= MAX_BYTES).then_some(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn update_preserves_types_comments_and_other_groups() {
        let source =
            "# profile\n[appearance]\nsenderIcons = true # visible senders\n[other]\nx = 42\n";
        let changes = json!({"appearance":{"senderIcons":false,"previewLines":0},
            "tabs":{"session":{"active":0,"pages":[{"view":"inbox","pane":"right"}]}},
            "shortcuts":{"overrides":{"message.read":"R"}}});
        let output = patch(source, &changes).unwrap();
        assert!(output.contains("# profile"));
        assert!(output.contains("false # visible senders"));
        let saved = parse(&output).unwrap();
        assert_eq!(saved["other"]["x"], 42);
        for group in ["appearance", "shortcuts", "tabs"] {
            assert_eq!(saved[group], changes[group]);
        }
        assert!(patch("[broken", &changes).is_none());
        assert!(patch("appearance = 1", &changes).is_none());
    }
}
