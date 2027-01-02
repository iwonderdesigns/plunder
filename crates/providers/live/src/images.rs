//! The browser never connects to an image host. Resolve once, filter the
//! actual socket addresses, reject redirects, and return only decoded rasters.
use super::*;
use image::{ImageFormat, ImageReader, Limits};
use plunder_mail::reader::RemoteImage;
use std::{
    net::IpAddr,
    time::{Duration, Instant},
};
use ureq::unversioned::{
    resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
    transport::{DefaultConnector, NextTimeout},
};

const MAX_FILE: usize = 3 * 1024 * 1024;
const MAX_ICON: usize = 256 * 1024;
const MAX_TOTAL: usize = 12 * 1024 * 1024;
const MAX_PIXELS: u64 = 6_000_000;

fn public(ip: IpAddr) -> bool {
    let IpAddr::V4(ip) = ip else { return false };
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_documentation()
        && !matches!(
            ip.octets(),
            [0 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [192, 0, 0, _]
                | [192, 88, 99, _]
                | [198, 18..=19, ..]
        )
}

#[derive(Debug)]
struct PublicOnly;
impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> std::result::Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = DefaultResolver::default().resolve(uri, config, timeout)?;
        if addrs.iter().all(|a| a.port() == 443 && public(a.ip())) {
            Ok(addrs)
        } else {
            Err(ureq::Error::HostNotFound)
        }
    }
}

fn allowed(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.domain().is_some_and(|host| {
            host.contains('.')
                && !host.ends_with('.')
                && ![".local", ".internal", ".localhost", ".home.arpa", ".onion"]
                    .iter()
                    .any(|end| host.ends_with(end))
        })
}

fn fetch(url: &str) -> Option<Vec<u8>> {
    fetch_image(url, false)
}

fn fetch_image(url: &str, icon: bool) -> Option<Vec<u8>> {
    if !allowed(url) {
        return None;
    }
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .proxy(None)
        .max_redirects(0)
        .ip_family(ureq::config::IpFamily::Ipv4Only)
        .timeout_global(Some(Duration::from_secs(4)))
        .build();
    let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), PublicOnly);
    let mut response = agent.get(url).call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let mime = response
        .headers()
        .get("content-type")?
        .to_str()
        .ok()?
        .split(';')
        .next()?
        .trim();
    if !matches!(
        mime,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp"
    ) && !(icon
        && matches!(
            mime,
            "image/x-icon" | "image/vnd.microsoft.icon" | "image/ico" | "application/octet-stream"
        ))
    {
        return None;
    }
    response
        .body_mut()
        .with_config()
        .limit(if icon { MAX_ICON } else { MAX_FILE } as u64)
        .read_to_vec()
        .ok()
}

fn decode(data: &[u8], protect: bool, pixels: &mut u64) -> Option<image::DynamicImage> {
    decode_image(data, protect, pixels, false)
}

fn decode_image(
    data: &[u8],
    protect: bool,
    pixels: &mut u64,
    icon: bool,
) -> Option<image::DynamicImage> {
    if data.len() > if icon { MAX_ICON } else { MAX_FILE } {
        return None;
    }
    let format = image::guess_format(data).ok()?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
    ) && !(icon && format == ImageFormat::Ico)
    {
        return None;
    }
    let read = || ImageReader::with_format(io::Cursor::new(data), format);
    let (w, h) = read().into_dimensions().ok()?;
    let area = u64::from(w) * u64::from(h);
    if w == 0 || h == 0 || (protect && w.min(h) <= 2) || area > MAX_PIXELS || area > *pixels {
        return None;
    }
    *pixels -= area;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    let mut reader = read();
    reader.limits(limits);
    reader.decode().ok()
}

// Only an actual mailbox supplies a domain. Never turn display text or
// arbitrary header fragments into a URL, even for a truncated desktop row.
pub(super) fn sender_domain(sender: &str) -> Option<String> {
    if sender.len() > 512 {
        return None;
    }
    let mailbox = sender.parse::<lettre::message::Mailbox>().ok()?;
    let domain = mailbox.email.domain().to_ascii_lowercase();
    icon_url(&domain)?;
    Some(domain)
}

fn icon_url(domain: &str) -> Option<String> {
    if domain.len() > 253
        || domain.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        || matches!(domain.rsplit('.').next()?, "invalid" | "example" | "test")
    {
        return None;
    }
    let url = format!("https://{domain}/favicon.ico");
    allowed(&url).then_some(url)
}

fn favicon(domain: &str, get: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let data = get(&icon_url(domain)?)?;
    let mut pixels = 512 * 512;
    let icon = decode_image(&data, true, &mut pixels, true)?;
    if icon.width().min(icon.height()) < 8 || icon.width().max(icon.height()) > 512 {
        return None;
    }
    encode_png(icon.thumbnail(64, 64))
}

pub(super) fn fetch_favicon(domain: &str) -> Option<Vec<u8>> {
    favicon(domain, |url| fetch_image(url, true))
}

fn raster(data: &[u8], protect: bool, pixels: &mut u64) -> Option<Vec<u8>> {
    encode_png(decode(data, protect, pixels)?)
}

pub(super) fn ocr_source(data: &[u8]) -> Option<Vec<u8>> {
    let mut budget = MAX_PIXELS;
    raster(data, false, &mut budget)
}

pub(super) fn thumbnail(data: &[u8]) -> Option<Vec<u8>> {
    let mut budget = MAX_PIXELS;
    let image = decode(data, false, &mut budget)?;
    encode_png(if image.width() > 480 || image.height() > 320 {
        image.thumbnail(480, 320)
    } else {
        image
    })
}

fn encode_png(decoded: image::DynamicImage) -> Option<Vec<u8>> {
    let mut png = io::Cursor::new(Vec::new());
    decoded.write_to(&mut png, ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

fn collect(
    images: &[RemoteImage],
    protect: bool,
    mut get: impl FnMut(&str) -> Option<Vec<u8>>,
) -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut remaining = MAX_TOTAL;
    let mut pixels = 16_000_000;
    let mut output = serde_json::Map::new();
    for (i, img) in images.iter().take(32).enumerate() {
        if Instant::now() >= deadline || remaining == 0 || pixels == 0 {
            break;
        }
        if (protect && img.tracker) || !allowed(&img.url) {
            continue;
        }
        let Some(bytes) = get(&img.url) else { continue };
        remaining = remaining.saturating_sub(bytes.len());
        if remaining == 0 {
            break;
        }
        if let Some(png) = raster(&bytes, protect, &mut pixels)
            && png.len() <= remaining
        {
            remaining -= png.len();
            output.insert(i.to_string(), Value::String(STANDARD.encode(png)));
        }
    }
    Value::Object(output)
}

impl Profile {
    // Only explicit approval saves decoded, re-encoded images. Reopening
    // never needs to repeat the request to the sender.
    fn save_images(
        &self,
        a: &str,
        id: &str,
        protect: bool,
        loaded: &Value,
        limit: i64,
    ) -> Result<()> {
        let data = serde_json::to_vec(loaded).map_err(invalid)?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO reader_rasters VALUES(?,?,?,?,?)",
            params![a, id, self.generation(a)?, protect, data],
        )?;
        tx.execute("DELETE FROM reader_rasters WHERE rowid IN (
            SELECT rowid FROM (SELECT rowid,sum(length(data)) OVER (ORDER BY rowid DESC) AS bytes FROM reader_rasters)
            WHERE bytes>?)",[limit])?;
        tx.commit()?;
        Ok(())
    }

    pub(super) fn saved_images(&self, a: &str, id: &str, protect: bool) -> Result<Option<Value>> {
        let data: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT data FROM reader_rasters JOIN connections USING(a,generation)
             WHERE a=? AND id=? AND protected>=?",
                params![a, id, protect],
                |row| row.get(0),
            )
            .optional()?;
        Ok(data.and_then(|bytes| serde_json::from_slice(&bytes).ok()))
    }

    pub(super) fn desktop_images(&self, a: &str, v: &Value) -> Result<()> {
        self.check_generation(a, v)?;
        let id = field(v, "id")?;
        let protect = v["blockPixels"].as_bool().ok_or(Error::Invalid)?;
        let read = || {
            self.db.query_row("SELECT refs,document FROM reader_images JOIN reader_html USING(a,id) WHERE a=? AND id=? AND document IS NOT NULL",params![a,id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()
        };
        let mut stored = read()?;
        if stored.is_none() && v["once"] == true && self.document(a, id)?.is_some() {
            // Old sanitized documents didn't retain any image references.
            self.part_bytes(a, id, 0, true)?;
            stored = read()?;
        }
        let (refs, document) = stored.ok_or(Error::Missing)?;
        let images: Vec<RemoteImage> = serde_json::from_str(&refs).map_err(invalid)?;
        let loaded = collect(&images, protect, fetch);
        if v["once"] == true && loaded.as_object().is_some_and(|map| !map.is_empty()) {
            self.save_images(a, id, protect, &loaded, 64 * 1024 * 1024)?;
        }
        println!(
            "{}",
            json!({"document":document,"images":loaded,"imageCount":images.len()})
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_generation_cannot_authorize_images() {
        let p = sync::fixtures::profile();
        p.pull("a", &mut sync::fixtures::complete("Message"))
            .unwrap();
        let input = json!({"id":"same","generation":"stale","once":true,"blockPixels":false});
        assert_eq!(p.desktop_images("a", &input), Err(Error::Stale));
    }
    #[test]
    fn saved_images_follow_document_generation_protection_and_budget() {
        let p = sync::fixtures::profile();
        let images = json!({"0":"fixture"});
        for a in ["a", "b"] {
            p.pull(a, &mut sync::fixtures::complete("Message")).unwrap();
            p.db.execute("INSERT INTO reader_images VALUES(?,'same','[]')", [a])
                .unwrap();
        }
        let save = |a: &str, protect| {
            p.save_images(a, "same", protect, &images, images.to_string().len() as i64)
                .unwrap()
        };
        let get = |a: &str, protect| p.saved_images(a, "same", protect).unwrap();
        p.db.execute_batch(
            "INSERT INTO reader_html VALUES('a','same','<p>Cover</p>');
            INSERT INTO parts VALUES('a','same',0,x'41');",
        )
        .unwrap();
        let input = json!({"generation":p.generation("a").unwrap(),"id":"same"});
        save("a", false);
        assert!(p.desktop_read("a", &input).unwrap()["images"].is_null());
        assert_eq!(get("a", false), Some(images.clone()));
        assert_eq!(get("a", true), None);
        assert_eq!(get("b", false), None);
        save("b", true);
        assert_eq!(get("a", false), None);
        assert_eq!(get("b", true), Some(images.clone()));
        p.db.execute("UPDATE connections SET generation='new' WHERE a='b'", [])
            .unwrap();
        assert_eq!(get("b", false), None);
        save("a", true);
        assert_eq!(p.desktop_read("a", &input).unwrap()["images"], images);
        p.db.execute(
            "INSERT OR REPLACE INTO reader_images VALUES('a','same','[]')",
            [],
        )
        .unwrap();
        assert_eq!(get("a", false), None);
    }
    fn png(n: u32) -> Vec<u8> {
        let mut bytes = io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(n, n)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }
    #[test]
    fn favicon_uses_only_the_sender_host_and_returns_bounded_png() {
        assert_eq!(
            sender_domain("Maya Chen <maya@Studio.Example.ORG>").as_deref(),
            Some("studio.example.org")
        );
        for bad in [
            "No address",
            "bad@localhost",
            "a@192.168.0.1",
            "a@site.local",
            "a@host.invalid",
            "a@site.org/path",
            "a@example.org, b@other.org",
        ] {
            assert_eq!(sender_domain(bad), None, "{bad}");
        }
        for host in [
            "site.org:444",
            "user@site.org",
            "site.org/path",
            "127.0.0.1",
            "site.internal",
        ] {
            assert!(favicon(host, |_| panic!("untrusted host")).is_none());
        }
        let mut ico = io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(128, 128)
            .write_to(&mut ico, ImageFormat::Ico)
            .unwrap();
        let icon = favicon("studio.example.org", |url| {
            assert_eq!(url, "https://studio.example.org/favicon.ico");
            Some(ico.into_inner())
        })
        .unwrap();
        assert_eq!(image::guess_format(&icon).unwrap(), ImageFormat::Png);
        assert_eq!(image::load_from_memory(&icon).unwrap().width(), 64);
        for data in [png(1), png(513), b"<svg/>".to_vec(), vec![0; MAX_ICON + 1]] {
            assert!(favicon("studio.example.org", |_| Some(data)).is_none());
        }
    }

    #[test]
    fn attachment_thumbnails_use_bounded_rasters() {
        let thumb = thumbnail(&png(800)).unwrap();
        let decoded = image::load_from_memory(&thumb).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (320, 320));
        assert!(thumbnail(b"<svg/>").is_none());
        assert!(thumbnail(&vec![0; MAX_FILE + 1]).is_none());
    }
    #[test]
    fn reject_local_networks_and_non_https() {
        for ip in [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.4",
            "100.64.0.1",
            "169.254.169.254",
            "192.168.0.1",
            "172.31.9.8",
            "198.18.0.1",
            "224.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(!public(ip.parse().unwrap()))
        }
        for url in [
            "http://cdn.example.org/i",
            "https://127.1/p",
            "https://host.local/p",
            "https://a:b@host.example.org/p",
            "https://host.example.org:8080/p",
            "file:///x",
            "data:image/png,x",
        ] {
            assert!(!allowed(url));
        }
        assert!(allowed("https://cdn.example.org/i"));
    }
    #[test]
    fn suppress_before_fetch_and_bound_decoding() {
        let doc=plunder_mail::reader::sanitize(r#"<img src="https://cdn.example.org/art"><img width=1 src="https://cdn.example.org/b">"#).unwrap();
        let mut calls = 0;
        let result = collect(&doc.images, true, |_| {
            calls += 1;
            Some(png(10))
        });
        assert_eq!(calls, 1);
        assert!(result["0"].is_string() && result["1"].is_null());
        assert!(collect(&doc.images, false, |_| Some(png(1)))["1"].is_string());
        let mut pixels = 100;
        assert!(raster(&png(10), true, &mut pixels).is_some());
        assert_eq!(pixels, 0);
        assert!(raster(&png(4), true, &mut pixels).is_none());
        pixels = 100;
        assert!(raster(&png(1), true, &mut pixels).is_none());
        assert!(raster(&vec![0; MAX_FILE + 1], false, &mut pixels).is_none());
        assert!(raster(b"<svg/>", false, &mut pixels).is_none());
    }
}
