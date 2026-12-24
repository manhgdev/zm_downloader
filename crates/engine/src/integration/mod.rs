pub mod config;
pub mod formats;
use crate::net::{self, Result};
use config::{Config, Operation, Secret};
use reqwest::{
    Url,
    header::{HeaderName, HeaderValue},
};
use serde_json::{Value, json};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// A provider response that was already resolved for one queued download.
#[derive(Clone)]
pub struct Checked {
    pub url: reqwest::Url,
    pub media: Arc<formats::MediaSet>,
    pub at: Instant,
}
impl Checked {
    pub fn valid(&self) -> bool {
        self.at.elapsed() < Duration::from_secs(180)
    }
}

#[derive(Clone)]
pub struct Provider {
    pub config: Config,
    pub key: Secret,
    #[cfg(test)]
    pub test_origin: Option<Url>,
}

impl Provider {
    pub fn new(config: Config, key: Secret) -> Result<Self> {
        config.validate()?;
        key.validate()?;
        Ok(Self {
            config,
            key,
            #[cfg(test)]
            test_origin: None,
        })
    }

    pub async fn resolve(&self, url: &Url) -> Result<formats::MediaSet> {
        net::validate(url)?;
        let response = self
            .call(
                Operation::Autolink,
                json!({self.config.field.clone():url.as_str()}),
            )
            .await?;
        formats::parse(&response, &self.config, url)
    }
    pub async fn search(&self, op: Operation, keyword: &str, offset: usize) -> Result<Value> {
        let body = match op {
            Operation::YouTube => json!({"keyword":keyword}),
            Operation::TikTok => json!({"keyword":keyword,"offset":offset,"count":12}),
            Operation::Autolink => return Err("API_MAP"),
        };
        self.call(op, body).await
    }
    async fn call(&self, op: Operation, body: Value) -> Result<Value> {
        let url = self.config.url(op)?;
        #[cfg(test)]
        if let Some(base) = &self.test_origin {
            assert_eq!(base.host_str(), Some("127.0.0.1"));
            return post(
                base.join(url.path()).map_err(|_| "API_URL")?,
                self.config.key_header()?,
                &self.key,
                body,
                true,
            )
            .await;
        }
        post(url, self.config.key_header()?, &self.key, body, false).await
    }
}
async fn post(
    url: Url,
    header: HeaderName,
    key: &Secret,
    body: Value,
    local_test: bool,
) -> Result<Value> {
    key.validate()?;
    let mut value = HeaderValue::from_str(key.value()).map_err(|_| "KEY_FORMAT")?;
    value.set_sensitive(true);
    let client = net::client(&url, 40, local_test).await?;
    let response = client
        .post(url)
        .header(header, value)
        .json(&body)
        .send()
        .await
        .map_err(net::request_error)?;
    let bytes = net::body(response, net::JSON_LIMIT).await?;
    let payload: Value = serde_json::from_slice(&bytes).map_err(|_| "API_JSON")?;
    check_envelope(&payload)?;
    Ok(payload)
}
fn check_envelope(data: &Value) -> Result<()> {
    let code = data.get("status").and_then(number);
    if let Some(n) = code
        && (204..=599).contains(&n)
    {
        net::status(n as u16)?
    }
    if data
        .get("error")
        .is_some_and(|e| !e.is_null() && e != false && e != 0 && e != "false" && e != "")
        || data["success"] == false
    {
        return Err("API_REJECTED");
    }
    if !data.is_object() && !data.is_array() {
        return Err("API_JSON");
    }
    Ok(())
}
pub fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}
pub fn string(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| v.as_u64().map(|n| n.to_string()))
}
pub fn clean(s: &str, limit: usize) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .take(limit)
        .collect::<String>()
        .trim()
        .to_string()
}
pub fn path<'a>(v: &'a Value, p: &str) -> Option<&'a Value> {
    p.split('.').try_fold(v, |v, k| v.get(k))
}
#[cfg(test)]
mod tests;
