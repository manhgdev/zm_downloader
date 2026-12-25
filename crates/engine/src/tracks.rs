//! Stage unencrypted tracks in the destination directory, then copy encoded
//! samples into a new container. No external process, credentials or network
//! access are involved in the muxer. Only the async caller publishes a file.
use crate::{
    fast,
    net::{self, Result},
    transfer::{self, MAX, Meter, Outcome},
};
use reqwest::Url;
use std::{
    io::{BufReader, BufWriter, Seek, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};
use telluride::container::{self, Family, MuxError, Target, TrackKind};
use tempfile::TempPath;
use tokio::{fs::File, io::AsyncWriteExt, sync::watch};

pub struct Part {
    pub file: File,
    pub path: TempPath,
}
impl Part {
    pub async fn new(dir: &Path) -> Result<Self> {
        let (file, path) = transfer::temporary(dir.to_owned()).await?;
        Ok(Self { file, path })
    }
    pub async fn finish(
        self,
        dir: &Path,
        name: &str,
        ext: &str,
        tx: &watch::Sender<Meter>,
    ) -> Outcome {
        let mut file = self.file;
        file.flush().await.map_err(|_| "IO")?;
        let len = file.metadata().await.map_err(|_| "IO")?.len();
        if len == 0 || len > MAX {
            return Err("SIZE");
        }
        let result =
            transfer::publish(file, self.path, dir.join(format!("ZM-{name}.{ext}"))).await?;
        tx.send_replace((len, Some(len)));
        Ok(result)
    }
}

fn failure(error: MuxError) -> &'static str {
    match error {
        MuxError::Io(_) => "IO",
        _ => "MUX",
    }
}

// Bound the output too. A malformed sample table may refer to the same byte
// range many times. Keep the final name private until verification succeeds.
struct Output {
    file: std::fs::File,
    position: u64,
}
impl Write for Output {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.position.saturating_add(buf.len() as u64) > MAX {
            return Err(std::io::Error::other("Output size limit"));
        }
        let n = self.file.write(buf)?;
        self.position += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}
impl Seek for Output {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.position = self.file.seek(pos)?;
        Ok(self.position)
    }
}

fn inspect(reader: &mut BufReader<std::fs::File>) -> Result<(Family, bool, bool)> {
    let (family, tracks) = container::demux(reader).map_err(failure)?;
    let mut video = false;
    let mut audio = false;
    for track in tracks {
        if track
            .meta
            .mp4_entry
            .as_deref()
            .is_some_and(|entry| matches!(entry.get(4..8), Some(b"enca" | b"encv")))
        {
            return Err("PROTECTED");
        }
        if !track.samples.is_empty() {
            if cfg!(target_os = "ios")
                && matches!(
                    track.meta.codec,
                    container::Codec::Av1
                        | container::Codec::Vp9
                        | container::Codec::Vp8
                        | container::Codec::Vorbis
                        | container::Codec::Opus
                )
            {
                return Err("CODEC");
            }
            match track.meta.kind {
                TrackKind::Video => video = true,
                TrackKind::Audio => audio = true,
            }
        }
    }
    reader.rewind().map_err(|_| "IO")?;
    Ok((family, video, audio))
}

/// Inspect the codecs of a finished file without decoding or modifying it.
pub async fn codecs(path: &Path) -> Result<Vec<&'static str>> {
    let file = std::fs::File::open(path).map_err(|_| "GONE")?;
    tokio::task::spawn_blocking(move || {
        let (_, tracks) = container::demux(&mut BufReader::new(file)).map_err(failure)?;
        Ok(tracks
            .iter()
            .filter(|t| !t.samples.is_empty())
            .map(|t| match t.meta.codec {
                container::Codec::H264 => "h264",
                container::Codec::H265 => "hevc",
                container::Codec::Av1 => "av1",
                container::Codec::Vp9 => "vp9",
                container::Codec::Vp8 => "vp8",
                container::Codec::Aac => "aac",
                container::Codec::Opus => "opus",
                container::Codec::Vorbis => "vorbis",
                container::Codec::Mp3 => "mp3",
                _ => "unknown",
            })
            .collect())
    })
    .await
    .map_err(|_| "MUX")?
}

pub async fn verify(file: &File, expected: crate::integration::formats::Kind) -> Result<()> {
    let input = file.try_clone().await.map_err(|_| "IO")?.into_std().await;
    tokio::task::spawn_blocking(move || {
        let (_, video, audio) = inspect(&mut BufReader::new(input))?;
        match expected {
            crate::integration::formats::Kind::Video if !video => Err("FORMAT"),
            crate::integration::formats::Kind::Audio if !audio => Err("NO_AUDIO"),
            _ => Ok(()),
        }
    })
    .await
    .map_err(|_| "MUX")?
}
pub enum Operation {
    Merge(Part),
    Audio,
    Transport,
}

pub async fn process(dir: &Path, input: Part, op: Operation) -> Result<(Part, &'static str)> {
    let output = Part::new(dir).await?;
    let out = output.file.into_std().await;
    let source = input.file.into_std().await;
    let transport = matches!(op, Operation::Transport);
    let second = match op {
        Operation::Merge(Part { file, path }) => Some((file.into_std().await, path)),
        _ => None,
    };
    let path = output.path;
    let (file, ext) = tokio::task::spawn_blocking(move || {
        let mut src = BufReader::with_capacity(256 * 1024, source);
        src.rewind().map_err(|_| "IO")?;
        let out = BufWriter::with_capacity(
            512 * 1024,
            Output {
                file: out,
                position: 0,
            },
        );
        let (mut writer, ext, both) = if transport {
            (
                container::remux_ts(src, out).map_err(failure)?,
                "mp4",
                false,
            )
        } else if let Some((other, _temp)) = second {
            let mut audio = BufReader::with_capacity(256 * 1024, other);
            let (vfam, video, _) = inspect(&mut src)?;
            let (afam, _, sound) = inspect(&mut audio)?;
            if !video || !sound {
                return Err("SEPARATE_AV");
            }
            let (target, ext) = match (vfam, afam) {
                (Family::Mp4, Family::Mp4) => (Target::Mp4, "mp4"),
                (Family::Matroska, Family::Matroska) => (Target::WebM, "webm"),
                _ => (Target::Matroska, "mkv"),
            };
            (
                container::merge(&mut src, &mut audio, out, target).map_err(failure)?,
                ext,
                true,
            )
        } else {
            if !inspect(&mut src)?.2 {
                return Err("NO_AUDIO");
            }
            let (writer, target) = container::extract_audio(&mut src, out).map_err(failure)?;
            let ext = match target {
                Target::Mp4 => "m4a",
                Target::WebM => "webm",
                Target::Matroska => "mka",
            };
            (writer, ext, false)
        };
        writer.flush().map_err(|_| "IO")?;
        let file = writer.into_inner().map_err(|_| "IO")?.file;
        let mut reader = BufReader::new(file);
        let (_, video, audio) = inspect(&mut reader)?;
        if (both && (!video || !audio)) || (!video && !audio) || (!transport && !both && video) {
            return Err("MUX");
        }
        Ok((reader.into_inner(), ext))
    })
    .await
    .map_err(|_| "MUX")??;
    Ok((
        Part {
            file: File::from_std(file),
            path,
        },
        ext,
    ))
}

// Some public DASH players serve only finite byte ranges. Use a bounded
// request, verify Content-Range and only append contiguous bytes of one file.
pub(crate) fn range_size(
    header: &str,
    start: u64,
    requested_end: u64,
    known: Option<u64>,
) -> Result<(u64, u64)> {
    let (span, total) = header
        .strip_prefix("bytes ")
        .and_then(|s| s.split_once('/'))
        .ok_or("SIZE")?;
    let total = total.parse::<u64>().map_err(|_| "SIZE")?;
    if total <= start || known.is_some_and(|n| n != total) {
        return Err("SIZE");
    }
    // Oversized media is a limit, not a truncated transfer — pick another
    // format upstream when `clen` is known; still refuse here as a backstop.
    if total > MAX {
        return Err("LIMIT");
    }
    let end = requested_end.min(total - 1);
    if span != format!("{start}-{end}") {
        return Err("SIZE");
    }
    Ok((end - start + 1, total))
}
fn publish(tx: &watch::Sender<Meter>, done: u64, expected: &AtomicU64) {
    let total = expected.load(Relaxed);
    tx.send_replace((done, (total > 0).then_some(total)));
}

pub async fn fetch(
    dir: &Path,
    url: &Url,
    context: Option<&crate::native::PageContext>,
    tx: &watch::Sender<Meter>,
    downloaded: &AtomicU64,
    expected: &AtomicU64,
) -> Result<Part> {
    #[cfg(test)]
    if crate::sample::enabled() {
        return crate::sample::fetch(dir, url, context, tx).await;
    }
    let client = net::client(url, 7200, false).await?;
    let mut part = Part::new(dir).await?;
    // Prefer bounded ranges on Range-capable CDNs (YouTube, Bilibili, common
    // progressive hosts). Signed URLs still honour Range without page context.
    let googlevideo = crate::net::googlevideo(url);
    let ranged = crate::net::range_cdn(url) || context.is_some_and(|ctx| ctx.ranged(url));
    let piece = fast::piece_size(url);
    let mut offset = 0;
    let mut total = None;
    let mut sized = false;
    let mut prefix = Vec::with_capacity(32);
    // Live request URL: googlevideo may hop edges via 302; keep Range on each hop.
    let mut media = url.clone();
    loop {
        // googlevideo: tiny first Range only to learn size + sniff, then open
        // every connection at once (a full 10 MiB probe would delay the ramp).
        let end = if ranged && googlevideo && fast::connections() > 1 && total.is_none() {
            (offset + 256 * 1024 - 1).min(MAX - 1)
        } else {
            (offset + piece - 1).min(total.unwrap_or(MAX) - 1)
        };
        // CDN early-close on the first piece used to surface as SIZE with no
        // retry; a few attempts recover flaky googlevideo edges.
        let mut piece_attempt = 0u32;
        let got = loop {
            let mut headers = net::with_policy(
                &media,
                context.map_or_else(reqwest::header::HeaderMap::new, |ctx| ctx.headers(&media)),
            );
            if ranged {
                headers.insert(
                    reqwest::header::RANGE,
                    format!("bytes={offset}-{end}").parse().map_err(|_| "URL")?,
                );
            }
            // Do not use transfer::follow: it re-GETs without Range and turns a
            // bounded probe into a full-body 200 that YouTube throttles / cuts.
            let mut res = net::get_with_headers(&client, &media, false, headers).await?;
            for redirects in 0..=4 {
                if !res.status().is_redirection() {
                    break;
                }
                if redirects == 4 {
                    return Err("REDIRECT");
                }
                let location = res
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or("REDIRECT")?;
                let next = media.join(location).map_err(|_| "REDIRECT")?;
                net::validate(&next).map_err(|_| "REDIRECT")?;
                media = next;
                let mut again = net::with_policy(
                    &media,
                    context.map_or_else(reqwest::header::HeaderMap::new, |ctx| ctx.headers(&media)),
                );
                if ranged {
                    again.insert(
                        reqwest::header::RANGE,
                        format!("bytes={offset}-{end}").parse().map_err(|_| "URL")?,
                    );
                }
                res = net::get_with_headers(&client, &media, false, again).await?;
            }
            #[cfg(test)]
            if std::env::var_os("ZM_TRACE_PUBLIC").is_some() {
                eprintln!(
                    "Track {} HTTP {} at {offset}",
                    media.domain().unwrap_or("media"),
                    res.status()
                );
            }
            let length = if ranged && res.status().as_u16() == 206 {
                let raw = res
                    .headers()
                    .get(reqwest::header::CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok())
                    .ok_or("SIZE")?;
                let (len, size) = range_size(raw, offset, end, total)?;
                if size - offset > MAX - downloaded.load(Relaxed) {
                    return Err("LIMIT");
                }
                if !sized {
                    expected.fetch_add(size, Relaxed);
                    sized = true;
                }
                total = Some(size);
                Some(len)
            } else {
                net::status(res.status().as_u16())?;
                if res.status().as_u16() != 200 || offset != 0 {
                    return Err("HTTP");
                }
                let length = res.content_length();
                if !sized && let Some(n) = length {
                    expected.fetch_add(n, Relaxed);
                    sized = true;
                }
                length
            };
            if length.is_some_and(|n| n > MAX - downloaded.load(Relaxed)) {
                return Err("LIMIT");
            }
            let mark = downloaded.load(Relaxed);
            let prefix_at = prefix.len();
            let mut got = 0u64;
            let read = async {
                while let Some(chunk) = res.chunk().await.map_err(net::request_error)? {
                    if chunk.len() as u64 > MAX - downloaded.load(Relaxed) {
                        return Err("LIMIT");
                    }
                    if prefix.len() < 32 {
                        prefix.extend_from_slice(&chunk[..chunk.len().min(32 - prefix.len())]);
                        if prefix.len() >= 12 && container::sniff(&prefix).is_none() {
                            return Err("FORMAT");
                        }
                    }
                    got += chunk.len() as u64;
                    if length.is_some_and(|len| got > len) {
                        return Err("SIZE");
                    }
                    let now =
                        downloaded.fetch_add(chunk.len() as u64, Relaxed) + chunk.len() as u64;
                    part.file.write_all(&chunk).await.map_err(|_| "IO")?;
                    publish(tx, now, expected);
                }
                if got == 0 || length.is_some_and(|len| len != got) {
                    return Err("SIZE");
                }
                Ok(got)
            }
            .await;
            match read {
                Ok(n) => break n,
                Err("SIZE") if piece_attempt < 3 => {
                    piece_attempt += 1;
                    let added = downloaded.load(Relaxed).saturating_sub(mark);
                    if added > 0 {
                        downloaded.fetch_sub(added, Relaxed);
                        publish(tx, downloaded.load(Relaxed), expected);
                    }
                    prefix.truncate(prefix_at);
                    part.file.set_len(offset).await.map_err(|_| "IO")?;
                    tokio::time::sleep(std::time::Duration::from_millis(
                        250 * u64::from(piece_attempt),
                    ))
                    .await;
                }
                Err(code) => return Err(code),
            }
        };
        offset += got;
        if total.is_none_or(|t| offset == t) {
            break;
        }
        // The first piece told us the size and that ranges work: fetch the rest
        // over several connections instead of one request after another.
        if let Some(size) = total.filter(|_| ranged && fast::connections() > 1) {
            part.file.flush().await.map_err(|_| "IO")?;
            let file = std::sync::Arc::new(
                part.file
                    .try_clone()
                    .await
                    .map_err(|_| "IO")?
                    .into_std()
                    .await,
            );
            file.set_len(size).map_err(|_| "IO")?;
            let headers = net::with_policy(
                &media,
                context.map_or_else(reqwest::header::HeaderMap::new, |ctx| ctx.headers(&media)),
            );
            let src = fast::Source {
                url: &media,
                headers: &headers,
                local_test: false,
            };
            let progress = fast::Progress {
                done: downloaded,
                tx,
                total: Some(expected),
                mine: None,
            };
            fast::fill(&src, file, offset, size, &progress).await?;
            break;
        }
    }
    if container::sniff(&prefix).is_none() {
        return Err("FORMAT");
    }
    part.file.flush().await.map_err(|_| "IO")?;
    Ok(part)
}
pub async fn pair(
    dir: &Path,
    name: &str,
    video: &Url,
    audio: &Url,
    context: Option<&crate::native::PageContext>,
    tx: &watch::Sender<Meter>,
) -> Outcome {
    let downloaded = AtomicU64::new(0);
    let expected = AtomicU64::new(0);
    // Video and audio are independent files: fetch both at once; `expected`
    // accumulates both Content-Lengths so percent reflects the merged job.
    let (video, audio) = tokio::try_join!(
        fetch(dir, video, context, tx, &downloaded, &expected),
        fetch(dir, audio, context, tx, &downloaded, &expected)
    )?;
    let (out, ext) = process(dir, video, Operation::Merge(audio)).await?;
    out.finish(dir, name, ext, tx).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_missing_or_mismatched_ranges() {
        assert_eq!(range_size("bytes 0-49/100", 0, 49, None), Ok((50, 100)));
        assert_eq!(
            range_size("bytes 50-99/100", 50, 120, Some(100)),
            Ok((50, 100))
        );
        for bad in [
            "bytes 1-49/100",
            "bytes 0-50/100",
            "bytes 0-49/*",
            "bytes 0-49/0",
            "bytes 0-49/101",
        ] {
            assert_eq!(range_size(bad, 0, 49, Some(100)), Err("SIZE"));
        }
        let over = format!("bytes 0-49/{}", MAX + 1);
        assert_eq!(range_size(&over, 0, 49, None), Err("LIMIT"));
    }
}
