//! One local query for the list, totals, anchors, bulk selection and smart folders.
use super::{json, sync};

struct Term<'a> {
    field: &'a str,
    value: &'a str,
}

// Keep unqualified text and multi-word field values as phrases. A new field
// starts only at a word boundary outside double quotes.
fn operator(prefix: &str, value: &str) -> bool {
    !prefix.is_empty()
        && prefix.bytes().all(|c| c.is_ascii_alphabetic())
        && !value.starts_with("//")
        && !["re", "fw", "fwd"]
            .iter()
            .any(|key| prefix.eq_ignore_ascii_case(key))
}

fn parse(query: &str) -> Option<Vec<Term<'_>>> {
    let mut terms = Vec::new();
    let mut rest = query.trim();
    while !rest.is_empty() {
        if terms.len() == 16 {
            return None;
        }
        let mut key = "";
        if let Some((prefix, value)) = rest.split_once(':')
            && operator(prefix, value)
        {
            key = [
                "from", "subject", "body", "file", "type", "content", "has", "is",
            ]
            .into_iter()
            .find(|k| k.eq_ignore_ascii_case(prefix))?;
            rest = value.trim_start();
        }
        let (value, tail) = if let Some(quoted) = rest.strip_prefix('"') {
            let (value, tail) = quoted.split_once('"')?;
            if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
                return None;
            }
            (value, tail)
        } else if matches!(key, "has" | "is") {
            rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()))
        } else {
            let end = rest
                .match_indices(char::is_whitespace)
                .find_map(|(i, _)| {
                    let next = rest[i..].trim_start();
                    let (p, v) = next.split_once(':')?;
                    operator(p, v).then_some(i)
                })
                .unwrap_or(rest.len());
            rest.split_at(end)
        };
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        let value = match key {
            "has" if value.eq_ignore_ascii_case("attachment") => "attachment",
            "has" => return None,
            "is" => ["read", "unread", "starred"]
                .into_iter()
                .find(|s| s.eq_ignore_ascii_case(value))?,
            "type" => value.strip_prefix('.').unwrap_or(value),
            _ => value,
        };
        if value.is_empty() {
            return None;
        }
        terms.push(Term { field: key, value });
        rest = tail.trim_start();
    }
    Some(terms)
}

// A delayed notification can only gain a match from newly cached content.
// Use the same parser here so quoted text and combined fields stay consistent.
pub(super) fn needs_content(q: &str) -> bool {
    parse(q).is_some_and(|terms| {
        terms
            .iter()
            .any(|t| !matches!(t.field, "from" | "subject" | "is"))
    })
}

pub(super) fn matches_header(q: &str, sender: &str, subject: &str, header: &sync::Header) -> bool {
    parse(q).is_some_and(|terms| {
        terms.iter().all(|t| match t.field {
            "from" => sender.contains(t.value),
            "subject" => subject.contains(t.value),
            "" => sender.contains(t.value) || subject.contains(t.value),
            "is" => match t.value {
                "read" => !header.unread,
                "unread" => header.unread,
                _ => header.starred || header.labels.iter().any(|l| l == "STARRED"),
            },
            _ => false,
        })
    })
}

pub(super) fn predicate(query: &str, attachments: bool) -> Option<(String, String)> {
    let terms = parse(query)?;
    if terms.is_empty() {
        return Some(("1".into(), String::new()));
    }
    let mut clauses = Vec::new();
    let mut values = Vec::new();
    let file_name = "EXISTS(SELECT 1 FROM manifests m,json_each(m.files) f
            WHERE m.a=h.owner AND m.id=h.id AND instr(lower(json_extract(f.value,'$.name')),lower(?3))>0)";
    let file_type = "EXISTS(SELECT 1 FROM manifests m,json_each(m.files) f
            WHERE m.a=h.owner AND m.id=h.id AND lower(substr(json_extract(f.value,'$.name'),-length(?3)-1))='.'||lower(?3))";
    let body = "EXISTS(SELECT 1 FROM parts b WHERE b.a=h.owner AND b.id=h.id AND b.part=0 AND instr(lower(cast(b.data AS TEXT)),lower(?3))>0)";
    let indexed = "EXISTS(SELECT 1 FROM attachment_text t WHERE t.a=h.owner AND t.id=h.id AND instr(lower(t.content),lower(?3))>0)";
    for (i, t) in terms.into_iter().enumerate() {
        let clause = match t.field {
            "from" => "instr(lower(h.sender),lower(?3))>0".into(),
            "subject" => "instr(lower(h.subject),lower(?3))>0".into(),
            "body" => body.into(),
            "content" => indexed.into(),
            "file" => file_name.into(),
            "type" => file_type.into(),
            "has" => "h.has_file".into(),
            "is" => match t.value {
                "read" => "NOT h.unread",
                "unread" => "h.unread",
                _ => "h.starred",
            }
            .into(),
            _ => format!(
                "(instr(lower(h.sender),lower(?3))>0 OR instr(lower(h.subject),lower(?3))>0 OR {file_name} OR {indexed} OR {})",
                if attachments { "0" } else { body }
            ),
        };
        // Only the bounded index appears in SQL. Values remain a single bound JSON parameter.
        clauses.push(clause.replace("?3", &format!("json_extract(?3,'$[{i}]')")));
        values.push(t.value);
    }
    Some((clauses.join(" AND "), json!(values).to_string()))
}
