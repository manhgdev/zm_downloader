//! Optional local exports. Leave managed library paths intact and never replace user files.
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};
use zm_engine::net;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Export {
    pub channel: String,
    pub template: String,
    pub metadata: bool,
    pub thumbnail: bool,
    pub subtitle: bool,
}

fn component(raw: &str, limit: usize) -> String {
    let mut result = String::new();
    for c in raw.chars() {
        let c = if c.is_alphanumeric() || " -_()".contains(c) {
            c
        } else {
            '_'
        };
        if result.len() + c.len_utf8() > limit {
            break;
        }
        result.push(c);
    }
    let trimmed = result.trim();
    if trimmed.is_empty() {
        "Media".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn directory(base: &Path, parts: &[String]) -> io::Result<PathBuf> {
    let mut p = base.to_path_buf();
    for name in parts {
        p.push(name);
        match std::fs::create_dir(&p) {
            Ok(()) => {}
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists
                    && std::fs::symlink_metadata(&p)?.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    Ok(p)
}

fn sidecar(path: &Path, ext: &str, data: &[u8]) -> io::Result<()> {
    std::fs::File::create_new(path.with_extension(ext))?.write_all(data)
}

async fn thumbnail(url: &str, path: &Path) -> Option<()> {
    let u = url::Url::parse(url).ok()?;
    net::validate(&u).ok()?;
    let (r, _) = net::public_get(&u).await.ok()?;
    let bytes = net::body(r, 5 * 1024 * 1024).await.ok()?;
    let ext = zm_engine::media::extension(&bytes, "", "").ok()?;
    if !matches!(ext, "jpg" | "png" | "webp" | "gif") {
        return None;
    }
    sidecar(path, &format!("thumb.{ext}"), &bytes).ok()
}

impl Export {
    pub async fn write(
        &self,
        base: &Path,
        file: &Path,
        job: &zm_core::Job,
        thumb: Option<&str>,
    ) -> io::Result<()> {
        let dir = directory(
            base,
            &[
                "Collections".into(),
                component(&job.source, 48),
                component(&self.channel, 80),
            ],
        )?;
        let ext = file
            .extension()
            .and_then(|x| x.to_str())
            .filter(|x| x.len() <= 10 && x.bytes().all(|b| b.is_ascii_alphanumeric()))
            .ok_or(io::ErrorKind::InvalidInput)?;
        let pattern = if self.template.is_empty() {
            "{title}"
        } else {
            &self.template
        };
        let stem = component(
            &pattern
                .chars()
                .take(160)
                .collect::<String>()
                .replace("{source}", &job.source)
                .replace("{channel}", &self.channel)
                .replace("{title}", &job.title),
            150,
        );
        let target = dir.join(format!("{stem}_{}.{}", job.id, ext));
        // An export is a separate directory entry which survives removal of the library job.
        std::fs::hard_link(file, &target)?;
        if self.metadata {
            let json = serde_json::json!({"id":job.id,"title":job.title,"platform":job.source,"channel":self.channel,"quality":job.quality});
            sidecar(&target, "json", json.to_string().as_bytes())?;
        }
        if self.thumbnail
            && let Some(url) = thumb
        {
            let _ = thumbnail(url, &target).await;
        }
        if self.subtitle
            && job.source == "Bilibili"
            && let Ok(text) = zm_engine::discovery::bilibili_subtitle(&job.url).await
        {
            sidecar(&target, "srt", text.as_bytes())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_path_components() {
        assert_eq!(component("../../a:b", 50), "______a_b");
        assert_eq!(component("Kênh Việt", 5), "Kênh");
        assert_eq!(component("", 10), "Media");
    }
}
