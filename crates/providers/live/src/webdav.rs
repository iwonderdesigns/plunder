//! A single user-reviewed file transfer. No grant or credential is persisted.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use plunder_plugin_host::policy::{Broker, Permission, Principal};
use url::Url;

fn destination(folder: &str, name: &str) -> Result<Url> {
    let mut url = Url::parse(folder).map_err(invalid)?;
    if url.scheme() != "https"
        || url.domain().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port().is_some()
        || folder.contains('\\')
        || name.contains(['/', '\\'])
        || name.trim_matches([' ', '.']).is_empty()
        || name.chars().any(char::is_control)
    {
        return Err(Error::Invalid);
    }
    url.path_segments_mut()
        .map_err(|_| Error::Invalid)?
        .pop_if_empty()
        .push(name);
    Ok(url)
}

impl Profile {
    pub(super) fn review_upload(&self, a: &str, v: &Value) -> Result<Url> {
        let (_, file) = self.selected_part(a, v)?;
        destination(field(v, "folder")?, field(&file, "name")?)
    }

    pub(super) fn upload_part(
        &self,
        a: &str,
        v: &Value,
        put: impl FnOnce(&Url, &[u8], &str, &str) -> Result<()>,
    ) -> Result<()> {
        let target = self.review_upload(a, v)?;
        let principal = Principal {
            plugin: "plunder.webdav".into(),
            artifact: "webdav-put-v1".into(),
            account: a.into(),
            generation: field(v, "generation")?.into(),
        };
        let mut broker = Broker::default();
        let permissions = |path: &str| {
            [
                Permission::AttachmentRead,
                Permission::Network {
                    domain: target.domain().unwrap_or_default().into(),
                },
                Permission::Upload {
                    destination: path.into(),
                },
            ]
        };
        if !broker.approve(
            principal.clone(),
            &permissions(target.as_str()),
            &permissions(field(v, "approvedTarget")?),
        ) {
            return Err(Error::Authorization);
        }
        let target = broker
            .upload_target(&principal, target.as_str(), false)
            .ok_or(Error::Authorization)?;
        let user = field(v, "username")?;
        let password = field(v, "password")?;
        if user.contains(':') || user.chars().any(char::is_control) {
            return Err(Error::Invalid);
        }
        let part = v["part"].as_u64().ok_or(Error::Invalid)? as usize;
        let bytes = self.part_bytes(a, field(v, "id")?, part, false)?;
        self.check_generation(a, v)?;
        put(&target, &bytes, user, password)
    }
}

pub(super) fn put(target: &Url, data: &[u8], user: &str, password: &str) -> Result<()> {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(std::time::Duration::from_secs(60)))
        .build();
    let auth = Zeroizing::new(format!("{user}:{password}"));
    let response = ureq::Agent::new_with_config(config)
        .put(target.as_str())
        .header(
            "Authorization",
            format!("Basic {}", STANDARD.encode(auth.as_bytes())),
        )
        .header("If-None-Match", "*")
        .header("Content-Type", "application/octet-stream")
        .send(data)
        .map_err(offline)?;
    if response.status().as_u16() != 201 {
        return Err(Error::Offline);
    }
    Ok(())
}

#[test]
fn webdav_checks_the_reviewed_target_before_reading_one_part() {
    let p = sync::fixtures::profile();
    p.pull("a", &mut sync::fixtures::complete("Files")).unwrap();
    p.db.execute(
        "INSERT INTO manifests VALUES('a','same',?,0)",
        [json!([{"part":1,"name":"A #1.pdf"}]).to_string()],
    )
    .unwrap();
    p.db.execute("INSERT INTO parts VALUES('a','same',1,?)", [b"fixture"])
        .unwrap();
    let mut request = json!({"generation":p.generation("a").unwrap(),"id":"same","part":1,"folder":"https://cloud.example.invalid/docs","username":"tester","password":"fixture"});
    let url = p.review_upload("a", &request).unwrap();
    assert_eq!(
        url.as_str(),
        "https://cloud.example.invalid/docs/A%20%231.pdf"
    );
    request["approvedTarget"] = json!(url.as_str());
    p.upload_part("a", &request, |target, data, _, _| {
        assert_eq!(target, &url);
        assert_eq!(data, b"fixture");
        Ok(())
    })
    .unwrap();
    request["folder"] = json!("https://other.example.invalid/docs");
    assert_eq!(
        p.upload_part("a", &request, |_, _, _, _| panic!()),
        Err(Error::Authorization)
    );
    for folder in [
        "http://cloud.example.invalid",
        "https://me@cloud.example.invalid",
        "https://cloud.example.invalid/?secret",
    ] {
        assert!(destination(folder, "file").is_err());
    }
}
