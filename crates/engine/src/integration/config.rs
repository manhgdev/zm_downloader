use crate::net::{self, Result};
use reqwest::{Url, header::HeaderName};
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroizing;

pub const TIKTOK_EXAMPLE: &str = "https://www.tiktok.com/@yeuphimzz/video/7237370304337628442";
pub const YOUTUBE_EXAMPLE: &str = "https://www.youtube.com/watch?v=ys_iaP5KNdg";
pub const BASE: &str = "https://api.zm.io.vn";
#[derive(Clone, Default)]
pub struct Secret(Zeroizing<String>);
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}
impl Secret {
    pub fn new(s: String) -> Self {
        Self(Zeroizing::new(s))
    }
    pub fn value(&self) -> &str {
        self.0.as_str()
    }
    pub fn empty(&self) -> bool {
        self.value().trim().is_empty()
    }
    pub fn validate(&self) -> Result<()> {
        let k = self.value();
        if self.empty() || k == "APIKEY" {
            return Err("API_KEY");
        }
        if k.len() > 2048 || !k.bytes().all(|b| b.is_ascii_graphic() || b == b' ') || k != k.trim()
        {
            return Err("KEY_FORMAT");
        }
        Ok(())
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    pub base: String,
    pub autolink: String,
    pub youtube: String,
    pub tiktok: String,
    pub header: String,
    pub field: String,
    pub media_path: String,
    pub url_path: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            base: BASE.into(),
            autolink: "/v1/social/autolink".into(),
            youtube: "/v1/social/youtube/search".into(),
            tiktok: "/v1/social/tiktok/search/item".into(),
            header: "apikey".into(),
            field: "url".into(),
            media_path: "medias".into(),
            url_path: "url".into(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Autolink,
    YouTube,
    TikTok,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Base,
    Autolink,
    YouTube,
    TikTok,
    Header,
    Body,
    Array,
    Media,
}
impl Config {
    pub fn get_mut(&mut self, f: Field) -> &mut String {
        match f {
            Field::Base => &mut self.base,
            Field::Autolink => &mut self.autolink,
            Field::YouTube => &mut self.youtube,
            Field::TikTok => &mut self.tiktok,
            Field::Header => &mut self.header,
            Field::Body => &mut self.field,
            Field::Array => &mut self.media_path,
            Field::Media => &mut self.url_path,
        }
    }
    pub fn url(&self, op: Operation) -> Result<Url> {
        let base = Url::parse(&self.base).map_err(|_| "API_URL")?;
        if base.path() != "/"
            || base.query().is_some()
            || base.fragment().is_some()
            || self.base.len() > 300
        {
            return Err("API_URL");
        }
        net::validate(&base)?;
        let path = match op {
            Operation::Autolink => &self.autolink,
            Operation::YouTube => &self.youtube,
            Operation::TikTok => &self.tiktok,
        };
        if !path.starts_with('/')
            || path.starts_with("//")
            || path.contains("..")
            || path.len() > 512
            || !path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/.-_~".contains(&b))
        {
            return Err("API_URL");
        }
        let url = base.join(path).map_err(|_| "API_URL")?;
        if base.origin() != url.origin() {
            return Err("API_URL");
        }
        Ok(url)
    }
    pub fn key_header(&self) -> Result<HeaderName> {
        let header = HeaderName::from_bytes(self.header.as_bytes()).map_err(|_| "API_HEADER")?;
        if self.header.len() > 64
            || matches!(
                header.as_str(),
                "cookie"
                    | "content-length"
                    | "host"
                    | "origin"
                    | "referer"
                    | "transfer-encoding"
                    | "content-type"
                    | "connection"
                    | "accept-encoding"
                    | "upgrade"
                    | "expect"
                    | "te"
                    | "trailer"
                    | "user-agent"
            )
            || header.as_str().starts_with("proxy-")
        {
            return Err("API_HEADER");
        }
        Ok(header)
    }
    pub fn validate(&self) -> Result<()> {
        for op in [Operation::Autolink, Operation::YouTube, Operation::TikTok] {
            self.url(op)?;
        }
        self.key_header()?;
        for field in [&self.field, &self.media_path, &self.url_path] {
            if field.len() > 128
                || !field.split('.').all(|s| {
                    !s.is_empty()
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                })
            {
                return Err("API_MAP");
            }
        }
        if self.field.contains('.') {
            return Err("API_MAP");
        }
        Ok(())
    }
    pub fn same_auth(&self, other: &Self) -> bool {
        self.base == other.base && self.header.eq_ignore_ascii_case(&other.header)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_contract() {
        let cfg = Config::default();
        assert!(cfg.validate().is_ok());
        assert_eq!(
            cfg.url(Operation::Autolink).unwrap().as_str(),
            "https://api.zm.io.vn/v1/social/autolink"
        );
        for path in [
            "//evil.org",
            "/\\evil.org",
            "/x?key=x",
            "/a#b",
            "/../x",
            "https://other.test",
        ] {
            assert!(
                Config {
                    autolink: path.into(),
                    ..cfg.clone()
                }
                .validate()
                .is_err()
            );
        }
        for header in [
            "Host",
            "cookie",
            "Proxy-Authorization",
            "x-key\r\nfoo",
            "content-type",
        ] {
            assert!(
                Config {
                    header: header.into(),
                    ..cfg.clone()
                }
                .validate()
                .is_err()
            );
        }
        let key = Secret::new("sample-secret".into());
        assert!(!format!("{key:?}").contains("sample"));
        assert!(!cfg.same_auth(&Config {
            base: "https://other.example".into(),
            ..cfg.clone()
        }));
    }
}
