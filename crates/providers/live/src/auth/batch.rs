//! Gmail HTTP batching reduces round trips. Every nested GET is charged.
//! Do not put writes in these envelopes or retry a failed envelope here.
use super::*;
use mailparse::MailHeaderMap;

pub(crate) const METADATA: &str = "format=metadata&metadataHeaders=Subject&metadataHeaders=From&metadataHeaders=Reply-To&metadataHeaders=To&metadataHeaders=Cc&metadataHeaders=Message-ID&metadataHeaders=In-Reply-To&metadataHeaders=References";
const MAX_GROUP: usize = 10;

impl Web {
    pub(crate) fn messages(&self, ids: &[&str], metadata: bool) -> Result<Vec<Option<Value>>> {
        let query = if metadata { METADATA } else { "format=minimal" };
        let mut out = Vec::with_capacity(ids.len());
        for group in ids.chunks(MAX_GROUP) {
            if let [id] = group {
                let url = format!(
                    "{}/messages/{}?{query}",
                    self.gmail_base(),
                    pages::safe_id(id)?
                );
                out.push(match self.get(&url) {
                    Err(Error::Missing) => None,
                    Ok(v) if v["id"] == *id => Some(v),
                    Ok(_) => return Err(Error::Invalid),
                    Err(e) => return Err(e),
                });
                continue;
            }
            let boundary = random()?;
            let mut body = String::new();
            for (i, id) in group.iter().enumerate() {
                let id = pages::safe_id(id)?;
                body.push_str(&format!("--{boundary}\r\nContent-Type: application/http\r\nContent-ID: <item{i}>\r\n\r\nGET /gmail/v1/users/me/messages/{id}?{query} HTTP/1.1\r\n\r\n"));
            }
            body.push_str(&format!("--{boundary}--\r\n"));
            let base = self.gmail_base().trim_end_matches("/gmail/v1/users/me");
            self.budget.charge(20 * group.len() as u32)?;
            connections::count("read_batches", 1);
            connections::count(
                if metadata { "metadata" } else { "flags" },
                group.len() as u64,
            );
            let mut response = self
                .agent
                .post(format!("{base}/batch/gmail/v1"))
                .header("Authorization", self.authorization.as_str())
                .header(
                    "Content-Type",
                    format!("multipart/mixed; boundary={boundary}"),
                )
                .send(body.as_bytes())
                .map_err(http)?;
            self.budget.observe(gmail_check(&mut response))?;
            let mime = response
                .headers()
                .get("Content-Type")
                .ok_or(Error::Invalid)?
                .to_str()
                .map_err(invalid)?;
            if !mime.to_ascii_lowercase().starts_with("multipart/mixed;") {
                return Err(Error::Invalid);
            }
            let mut bytes = format!("Content-Type: {mime}\r\n\r\n").into_bytes();
            bytes.extend(
                response
                    .body_mut()
                    .with_config()
                    .limit(8 * 1024 * 1024)
                    .read_to_vec()
                    .map_err(offline)?,
            );
            out.extend(self.budget.observe(parse(&bytes, group))?);
        }
        Ok(out)
    }
}

fn parse(bytes: &[u8], ids: &[&str]) -> Result<Vec<Option<Value>>> {
    let mime = mailparse::parse_mail(bytes).map_err(invalid)?;
    if mime.subparts.len() != ids.len() {
        return Err(Error::Invalid);
    }
    let mut values = vec![];
    for (i, (part, id)) in mime.subparts.iter().zip(ids).enumerate() {
        if part.ctype.mimetype != "application/http"
            || part.headers.get_first_value("Content-ID") != Some(format!("<response-item{i}>"))
        {
            return Err(Error::Invalid);
        }
        let raw = part.get_body_raw().map_err(invalid)?;
        let (head, body) = std::str::from_utf8(&raw)
            .map_err(invalid)?
            .split_once("\r\n\r\n")
            .ok_or(Error::Invalid)?;
        let mut lines = head.lines();
        let code = lines
            .next()
            .and_then(|s| s.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or(Error::Invalid)?;
        let mut reply = ureq::http::Response::builder().status(code);
        for line in lines {
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("retry-after")
            {
                reply = reply.header("Retry-After", value.trim());
            }
        }
        let response = reply
            .body(ureq::Body::builder().data(body.to_owned()))
            .map_err(invalid)?;
        values.push(match gmail_response(response) {
            Ok(v) if v["id"] == *id => Some(v),
            Ok(_) => return Err(Error::Invalid),
            Err(Error::Missing) => None,
            Err(e) => return Err(e),
        });
    }
    Ok(values)
}

#[test]
fn nested_quota_errors_honor_retry_after() {
    let raw=b"Content-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: application/http\r\nContent-ID: <response-item0>\r\n\r\nHTTP/1.1 403 Forbidden\r\nRetry-After: 173\r\n\r\n{\"error\":{\"errors\":[{\"reason\":\"userRateLimitExceeded\"}]}}\r\n--x--\r\n";
    assert_eq!(parse(raw, &["one"]), Err(Error::Throttled(173)));
}
