//! Convert the local newsletter format to inert text. Unsupported layouts
//! use the message's plain alternative. Never serialize a DOM back to Qt.
use scraper::{ElementRef, Html, Node};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    heading: String,
    paragraphs: Vec<String>,
    images_blocked: bool,
}

fn text(element: ElementRef<'_>, depth: usize, output: &mut String) -> Option<()> {
    if depth > 16 {
        return None;
    }
    for child in element.children() {
        match child.value() {
            Node::Text(value) => output.push_str(value),
            Node::Comment(_) => (),
            Node::Element(tag) => match tag.name() {
                "br" => output.push(' '),
                "strong" | "b" | "em" | "i" | "span" | "a" => {
                    text(ElementRef::wrap(child)?, depth + 1, output)?;
                }
                _ => return None,
            },
            _ => return None,
        }
    }
    Some(())
}

pub fn newsletter(source: &str) -> Option<Sheet> {
    if source.len() > 64 * 1024 {
        return None;
    }
    let document = Html::parse_document(source);
    let body = document
        .root_element()
        .child_elements()
        .find(|e| e.value().name() == "body")?;
    let mut sheet = Sheet {
        heading: String::new(),
        paragraphs: Vec::new(),
        images_blocked: false,
    };
    for child in body.children() {
        if matches!(child.value(), Node::Comment(_))
            || child.value().as_text().is_some_and(|s| s.trim().is_empty())
        {
            continue;
        }
        let element = ElementRef::wrap(child)?;
        let name = element.value().name();
        if name == "img" {
            sheet.images_blocked = true;
            continue;
        }
        let mut value = String::new();
        text(element, 0, &mut value)?;
        let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
        match name {
            "h1" if sheet.heading.is_empty() && sheet.paragraphs.is_empty() => {
                sheet.heading = value
            }
            "p" if !value.is_empty() && sheet.paragraphs.len() < 32 => sheet.paragraphs.push(value),
            _ => return None,
        }
    }
    (!sheet.heading.is_empty() && !sheet.paragraphs.is_empty()).then_some(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_text_without_attributes_or_resource_references() {
        let sheet = newsletter(
            r#"<style>body {background:url(ignored)}</style>
            <h1 onclick="ignored">A &amp; B</h1><img src="ignored">
            <p><a href="ignored"><b>Read</b> this</a><br>&lt;img&gt;</p>"#,
        )
        .unwrap();
        assert_eq!(sheet.heading, "A & B");
        assert_eq!(sheet.paragraphs, ["Read this <img>"]);
        assert!(sheet.images_blocked);
    }

    #[test]
    fn unsupported_or_excessive_input_requires_plain_text() {
        for part in [
            "<script>ignored</script>",
            "<iframe></iframe>",
            "<svg></svg>",
            "<object></object>",
            "<form></form>",
            "unwrapped",
        ] {
            assert!(newsletter(&format!("<h1>Heading</h1><p>Body</p>{part}")).is_none());
        }
        assert!(newsletter(&format!("<h1>Heading</h1><p>{}text</p>", "<b>".repeat(40))).is_none());
        assert!(newsletter(&"x".repeat(65537)).is_none());
    }
}

/// Generate inert paragraphs for HTML-only messages. Never pass markup,
/// styles, link targets or resource URLs to a rendering engine.
pub fn readable(source: &str) -> Option<String> {
    fn visit(e: ElementRef<'_>, out: &mut String, depth: usize) -> Option<()> {
        if depth > 64 {
            return None;
        }
        let name = e.value().name();
        if matches!(
            name,
            "script"
                | "style"
                | "head"
                | "template"
                | "iframe"
                | "object"
                | "svg"
                | "form"
                | "noscript"
        ) || e.value().attr("hidden").is_some()
        {
            return Some(());
        }
        let block = matches!(
            name,
            "div"
                | "p"
                | "br"
                | "tr"
                | "li"
                | "h1"
                | "h2"
                | "h3"
                | "section"
                | "blockquote"
                | "pre"
        );
        if block && !out.ends_with('\n') {
            out.push('\n');
        }
        if name == "li" {
            out.push_str("• ");
        }
        for child in e.children() {
            if let Some(node) = ElementRef::wrap(child) {
                visit(node, out, depth + 1)?;
            } else if let Node::Text(t) = child.value() {
                for c in t.chars() {
                    if !c.is_whitespace() {
                        out.push(c);
                    } else if !out.ends_with([' ', '\n']) {
                        out.push(' ');
                    }
                }
            }
        }
        if block && !out.ends_with('\n') {
            out.push('\n');
        }
        if name == "td" {
            out.push(' ');
        }
        Some(())
    }
    if source.len() > 2 * 1024 * 1024 {
        return None;
    }
    let doc = Html::parse_document(source);
    let mut out = String::new();
    visit(doc.root_element(), &mut out, 0)?;
    Some(out.trim().to_owned())
}

#[test]
fn readable_excludes_active_content_and_remote_resources() {
    assert_eq!(readable(r#"<style>bad</style><p>Hello <strong>team</strong></p><img src="https://example.invalid/track"><script>bad</script><a href="bad">Details</a>"#).unwrap(),"Hello team\nDetails");
}
