//! Inert decisions only. Never fetch an image, follow a link or send a receipt.
use plunder_domain::MessageKey;
use url::Url;

#[derive(Debug, PartialEq)]
pub enum ImageDecision {
    SuppressTracker,
    BlockRemote,
    AllowOnce,
}

pub fn image(
    message: MessageKey,
    exception: Option<MessageKey>,
    pixel: bool,
    suppress: bool,
) -> ImageDecision {
    if pixel && suppress {
        ImageDecision::SuppressTracker
    } else if exception == Some(message) {
        ImageDecision::AllowOnce
    } else {
        ImageDecision::BlockRemote
    }
}

pub struct Link<'a> {
    pub original: &'a str,
    pub cleaned: String,
}

// Preserve byte spelling and order of retained parameters, including duplicates.
pub fn review_link(raw: &str) -> Option<Link<'_>> {
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || raw.chars().any(char::is_control)
        || raw.trim() != raw
        || raw.contains('\\')
    {
        return None;
    }
    let mut cleaned = raw.to_string();
    let (before, fragment) = raw.split_at(raw.find('#').unwrap_or(raw.len()));
    if let Some((base, query)) = before.split_once('?') {
        let filtered = query
            .split('&')
            .filter(|segment| {
                let Some((name, _)) = url::form_urlencoded::parse(segment.as_bytes()).next() else {
                    return true;
                };
                let name = name.to_ascii_lowercase();
                !name.starts_with("utm_")
                    && !matches!(name.as_str(), "gclid" | "fbclid" | "mc_eid" | "mc_cid")
            })
            .collect::<Vec<_>>();
        if filtered.len() != query.split('&').count() {
            cleaned = base.to_owned();
            if !filtered.is_empty() {
                cleaned.push('?');
                cleaned.push_str(&filtered.join("&"));
            }
            cleaned.push_str(fragment);
        }
    }
    Some(Link {
        original: raw,
        cleaned,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plunder_domain::AccountId::*;
    #[test]
    fn exceptions_dont_follow_ids_or_override_tracker_policy() {
        let a = MessageKey {
            account_id: Work,
            id: 3,
        };
        let b = MessageKey {
            account_id: Personal,
            id: 3,
        };
        assert_eq!(image(b, Some(a), false, false), ImageDecision::BlockRemote);
        assert_eq!(
            image(a, Some(a), true, true),
            ImageDecision::SuppressTracker
        );
        assert_eq!(image(a, Some(a), true, false), ImageDecision::AllowOnce);
        assert_eq!(image(a, None, true, false), ImageDecision::BlockRemote);
    }
    #[test]
    fn preserve_original_and_unrelated_parameters() {
        let raw = "https://example.invalid/?a=%20&%75TM_medium=mail&a=+&gclid=x#here";
        let link = review_link(raw).unwrap();
        assert_eq!(link.original, raw);
        assert_eq!(link.cleaned, "https://example.invalid/?a=%20&a=+#here");
        for raw in [
            "javascript:alert(1)",
            "file:///tmp/a",
            "https://user:pass@example.invalid/",
        ] {
            assert!(review_link(raw).is_none());
        }
    }
}
