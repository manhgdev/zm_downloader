//! Ten-second network checks only. This module is compiled for tests only.
//! Fetch the MP4 index and the byte spans of the selected samples. A server
//! ignoring Range may supply a prefix, but never drain a long response to seek.
use crate::{
    native::PageContext,
    net::{self, Result},
    tracks::Part,
    transfer::{MAX, Meter},
};
use reqwest::{
    Url,
    header::{CONTENT_RANGE, HeaderMap, RANGE},
};
use std::{
    cell::Cell,
    io::{Cursor, Read, Seek, SeekFrom},
    path::Path,
};
use telluride::container::{
    Track, mp4_read,
    mp4_write::{Mp4Writer, SampleMeta},
};
use tokio::{io::AsyncWriteExt, sync::watch};

pub const SECONDS: u64 = 10;
const CAP: u64 = 24 * 1024 * 1024;
const INDEX_BLOCK: u64 = 16 * 1024;
tokio::task_local! { static NETWORK: Cell<u64>; }
tokio::task_local! { static SITE: &'static str; }

pub async fn for_site<T>(site: &'static str, work: impl Future<Output = T>) -> (T, u64) {
    SITE.scope(site, run(work)).await
}

pub async fn run<T>(work: impl Future<Output = T>) -> (T, u64) {
    NETWORK
        .scope(Cell::new(0), async {
            let out = work.await;
            (out, NETWORK.with(Cell::get))
        })
        .await
}
pub fn enabled() -> bool {
    NETWORK.try_with(|_| ()).is_ok()
}
fn record(bytes: usize) -> Result<()> {
    NETWORK.with(|n| {
        let next = n.get().saturating_add(bytes as u64);
        n.set(next);
        if next > CAP {
            Err("SAMPLE_SIZE")
        } else {
            Ok(())
        }
    })
}
// Check the remaining per-job budget before copying any segment or range.
// With chunked responses, count each chunk as it arrives, including on error.
pub async fn body(mut response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let remaining = NETWORK.with(|n| CAP.saturating_sub(n.get()));
    if remaining == 0 || response.content_length().is_some_and(|n| n > remaining) {
        return Err("SAMPLE_SIZE");
    }
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err("SIZE");
    }
    let mut output = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(net::request_error)? {
        record(chunk.len())?;
        if chunk.len() > limit - output.len() {
            return Err("SIZE");
        }
        output.extend_from_slice(&chunk);
    }
    Ok(output)
}

pub fn first_segments(mut media: m3u8_rs::MediaPlaylist) -> Result<m3u8_rs::MediaPlaylist> {
    let mut time = 0f64;
    let count = media
        .segments
        .iter()
        .take_while(|seg| {
            if time >= SECONDS as f64 {
                return false;
            }
            time += f64::from(seg.duration);
            true
        })
        .count();
    media.segments.truncate(count);
    // A whole long movie inside one HLS segment cannot be sampled safely.
    if media
        .segments
        .iter()
        .any(|s| s.duration > SECONDS as f32 + 0.5)
    {
        return Err("SAMPLE_RANGE");
    }
    Ok(media)
}

// Expose the real offsets to the MP4 reader. A gap is an error, never
// zero-filled data. The reader can seek over an mdat without fetching it.
#[derive(Default)]
struct Blocks {
    parts: Vec<(u64, Vec<u8>)>,
    pos: u64,
    len: u64,
}
impl Blocks {
    fn at(&self, pos: u64) -> Option<&[u8]> {
        self.parts.iter().rev().find_map(|(base, b)| {
            let offset = usize::try_from(pos.checked_sub(*base)?).ok()?;
            (offset < b.len()).then(|| &b[offset..])
        })
    }
}
impl Read for Blocks {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len || out.is_empty() {
            return Ok(0);
        }
        let slice = self.at(self.pos).ok_or(std::io::ErrorKind::UnexpectedEof)?;
        let n = slice
            .len()
            .min(out.len())
            .min((self.len - self.pos) as usize);
        out[..n].copy_from_slice(&slice[..n]);
        self.pos += n as u64;
        Ok(n)
    }
}
impl Seek for Blocks {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.pos = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
        }
        .ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

struct Remote {
    client: reqwest::Client,
    url: Url,
    headers: HeaderMap,
    size: Option<u64>,
    blocks: Blocks,
    requests: usize,
    sequential: Option<reqwest::Response>,
}
impl Remote {
    async fn ensure(&mut self, mut start: u64, end: u64, prefetch: bool) -> Result<()> {
        while start < end {
            if let Some(data) = self.blocks.at(start) {
                start += data.len() as u64;
                continue;
            }
            if self.size.is_some_and(|n| end > n) {
                return Err("SIZE");
            }
            if let Some(res) = &mut self.sequential {
                let prefix = self
                    .blocks
                    .parts
                    .last()
                    .map_or(0, |(at, b)| *at + b.len() as u64);
                // In particular, never pull a whole movie just to reach a tail moov.
                if prefix != start {
                    return Err("SAMPLE_RANGE");
                }
                let chunk = res
                    .chunk()
                    .await
                    .map_err(net::request_error)?
                    .ok_or("SIZE")?;
                record(chunk.len())?;
                self.blocks.parts.push((start, chunk.to_vec()));
                continue;
            }
            self.requests += 1;
            if self.requests > 64 {
                return Err("SAMPLE_RANGE");
            }
            let wanted = if prefetch {
                end.max(start + INDEX_BLOCK)
            } else {
                end
            };
            let next_block = self
                .blocks
                .parts
                .iter()
                .map(|(offset, _)| *offset)
                .filter(|offset| *offset > start)
                .min()
                .unwrap_or(MAX);
            let stop = wanted
                .min(next_block)
                .min(start + 1024 * 1024)
                .min(self.size.unwrap_or(MAX));
            let mut headers = self.headers.clone();
            headers.insert(
                RANGE,
                format!("bytes={start}-{}", stop - 1)
                    .parse()
                    .map_err(|_| "URL")?,
            );
            let res = net::get_with_headers(&self.client, &self.url, false, headers).await?;
            if res.status().is_redirection() && self.requests <= 4 {
                let next = self
                    .url
                    .join(
                        res.headers()
                            .get("location")
                            .and_then(|h| h.to_str().ok())
                            .ok_or("REDIRECT")?,
                    )
                    .map_err(|_| "REDIRECT")?;
                net::validate(&next)?;
                self.client = net::client(&next, 30, false).await?;
                self.url = next;
                self.headers.clear();
                continue;
            }
            let status = res.status().as_u16();
            if status == 200 && start == 0 && self.size.is_none() {
                self.size = Some(
                    res.content_length()
                        .filter(|n| (8..=MAX).contains(n))
                        .ok_or("SAMPLE_RANGE")?,
                );
                self.sequential = Some(res);
                continue;
            }
            if status != 206 {
                net::status(status)?;
                return Err("SAMPLE_RANGE");
            }
            let raw = res
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|h| h.to_str().ok())
                .ok_or("SIZE")?;
            let (length, total) = crate::tracks::range_size(raw, start, stop - 1, self.size)?;
            self.size = Some(total);
            let data = body(res, length as usize).await?;
            if data.len() as u64 != length {
                return Err("SIZE");
            }
            self.blocks.parts.push((start, data));
        }
        Ok(())
    }
    async fn index(&mut self) -> Result<Vec<Track>> {
        let (mut pos, mut moov, mut mdat, mut fragmented) = (0u64, false, false, false);
        for _ in 0..128 {
            if self.size.is_some_and(|n| pos + 8 > n) {
                break;
            }
            self.ensure(pos, (pos + 16).min(self.size.unwrap_or(MAX)), true)
                .await?;
            let len = self.size.ok_or("SIZE")?;
            self.blocks.len = len;
            self.blocks.pos = pos;
            let mut header = [0u8; 16];
            let n = (len - pos).min(16) as usize;
            self.blocks
                .read_exact(&mut header[..n])
                .map_err(|_| "SIZE")?;
            let size = match u32::from_be_bytes(header[..4].try_into().unwrap()) {
                0 => len - pos,
                1 if n == 16 => u64::from_be_bytes(header[8..].try_into().unwrap()),
                value => u64::from(value),
            };
            if size < 8 || size > len - pos {
                return Err("FORMAT");
            }
            let end = pos + size;
            let kind = &header[4..8];
            match kind {
                b"moov" | b"moof" => {
                    if size > 8 * 1024 * 1024 {
                        return Err("SAMPLE_SIZE");
                    }
                    self.ensure(pos, end, false).await?;
                    moov |= kind == b"moov";
                    fragmented |= kind == b"moof";
                }
                b"mdat" => mdat = true,
                b"pssh" => return Err("PROTECTED"),
                _ => {}
            }
            if moov && mdat && matches!(kind, b"mdat" | b"moov") {
                self.blocks.len = end;
                self.blocks.pos = 0;
                let tracks = mp4_read::read_tracks(&mut self.blocks).map_err(|_| "FORMAT")?;
                if !tracks.is_empty() && (!fragmented || end == len || tracks.iter().all(enough)) {
                    return Ok(tracks);
                }
                mdat = false;
            }
            pos = end;
        }
        Err("SAMPLE_RANGE")
    }
}
fn enough(t: &Track) -> bool {
    let Some((first, last)) = t.samples.first().zip(t.samples.last()) else {
        return false;
    };
    last.dts + i64::from(last.dur) - first.dts >= i64::from(t.meta.timescale) * SECONDS as i64
}
fn select(tracks: &mut [Track]) -> Result<Vec<(u64, u64)>> {
    // Apply the same origin and edit lists as the MP4 writer. A delayed
    // video track must finish at ten seconds on the shared movie timeline.
    let starts = tracks
        .iter()
        .filter_map(|t| {
            let pts = t.samples.iter().map(|s| s.dts + i64::from(s.cto)).min()?;
            Some((pts + t.meta.delay - t.meta.media_time, t.meta.timescale))
        })
        .collect::<Vec<_>>();
    let origin = telluride::container::origin_seconds(&starts);
    let mut spans = vec![];
    for t in tracks {
        if t.meta
            .mp4_entry
            .as_deref()
            .is_some_and(|e| matches!(e.get(4..8), Some(b"enca" | b"encv")))
        {
            return Err("PROTECTED");
        }
        if t.meta.timescale == 0 {
            return Err("FORMAT");
        }
        let end = (origin * f64::from(t.meta.timescale)).round() as i64 + t.meta.media_time
            - t.meta.delay
            + i64::from(t.meta.timescale) * SECONDS as i64;
        let count = t
            .samples
            .iter()
            .take_while(|s| s.dts + i64::from(s.cto) < end)
            .count();
        if count == 0 {
            return Err("FORMAT");
        }
        t.samples.truncate(count);
        for sample in &mut t.samples {
            let remaining = end - sample.dts - i64::from(sample.cto);
            sample.dur = sample.dur.min(remaining.min(i64::from(u32::MAX)) as u32);
            let stop = sample
                .offset
                .checked_add(u64::from(sample.size))
                .ok_or("SIZE")?;
            spans.push((sample.offset, stop));
        }
    }
    spans.sort_unstable();
    let mut groups: Vec<(u64, u64)> = vec![];
    for (at, end) in spans {
        if let Some(last) = groups.last_mut()
            && at <= last.1.saturating_add(4096)
        {
            last.1 = last.1.max(end);
        } else {
            groups.push((at, end));
        }
    }
    Ok(groups)
}
fn write_clip(mut input: impl Read + Seek, tracks: Vec<Track>) -> Result<Vec<u8>> {
    let mut mux = Mp4Writer::new(Cursor::new(Vec::new())).map_err(|_| "MUX")?;
    let mut buf = Vec::new();
    let mut bytes = 0u64;
    for t in tracks {
        let id = mux.add_track(t.meta).map_err(|_| "MUX")?;
        for s in t.samples {
            bytes += u64::from(s.size);
            if bytes > CAP {
                return Err("SAMPLE_SIZE");
            }
            input.seek(SeekFrom::Start(s.offset)).map_err(|_| "IO")?;
            buf.resize(s.size as usize, 0);
            input.read_exact(&mut buf).map_err(|_| "SIZE")?;
            mux.write_sample(
                id,
                SampleMeta {
                    dts: s.dts,
                    cto: s.cto,
                    dur: s.dur,
                    sync: s.sync,
                },
                &buf,
            )
            .map_err(|_| "MUX")?;
        }
    }
    Ok(mux.finish().map_err(|_| "MUX")?.into_inner())
}

async fn part(dir: &Path, data: Vec<u8>) -> Result<Part> {
    let mut out = Part::new(dir).await?;
    out.file.write_all(&data).await.map_err(|_| "IO")?;
    out.file.flush().await.map_err(|_| "IO")?;
    Ok(out)
}
pub async fn fetch(
    dir: &Path,
    url: &Url,
    context: Option<&PageContext>,
    tx: &watch::Sender<Meter>,
) -> Result<Part> {
    let mut remote = Remote {
        client: net::client(url, 30, false).await?,
        url: url.clone(),
        headers: context.map_or_else(HeaderMap::new, |c| c.headers(url)),
        size: None,
        blocks: Blocks::default(),
        requests: 0,
        sequential: None,
    };
    let mut tracks = remote.index().await?;
    let spans = select(&mut tracks)?;
    for (start, end) in spans {
        remote.ensure(start, end, false).await?;
        tx.send_replace((NETWORK.with(Cell::get), None));
    }
    let count = remote
        .blocks
        .parts
        .iter()
        .map(|(_, bytes)| bytes.len())
        .sum::<usize>();
    let full_length = remote.size.ok_or("SIZE")?;
    if let Ok(site) = SITE.try_with(|name| *name) {
        println!("RANGE\t{site}\t{}\t{count}\t{full_length}", remote.requests);
    }
    if std::env::var_os("ZM_TRACE_PUBLIC").is_some() {
        eprintln!(
            "Sample {} • {} requests • {} of {} bytes",
            url.domain().unwrap_or("media"),
            remote.requests,
            count,
            full_length
        );
    }
    remote.blocks.len = full_length;
    let data = write_clip(remote.blocks, tracks)?;
    part(dir, data).await
}
pub async fn trim(dir: &Path, raw: Part) -> Result<Part> {
    let mut src = raw.file.into_std().await;
    let mut tracks = mp4_read::read_tracks(&mut src).map_err(|_| "FORMAT")?;
    select(&mut tracks)?;
    let data = write_clip(src, tracks)?;
    part(dir, data).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use telluride::container::{Codec, Sample, TrackKind, TrackMeta};

    #[test]
    fn sparse_reader_skips_payload_without_hiding_missing_data() {
        let mut blocks = Blocks {
            parts: vec![(0, b"head".to_vec()), (1_000_000, b"tail".to_vec())],
            pos: 0,
            len: 1_000_004,
        };
        let mut bytes = [0; 4];
        blocks.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"head");
        assert_eq!(
            blocks.read(&mut bytes).unwrap_err().kind(),
            std::io::ErrorKind::UnexpectedEof
        );
        blocks.seek(SeekFrom::End(-4)).unwrap();
        blocks.read_exact(&mut bytes).unwrap();
        assert_eq!(&bytes, b"tail");
        assert_eq!(blocks.read(&mut bytes).unwrap(), 0);
        assert!(blocks.seek(SeekFrom::Start(0)).is_ok());
        assert!(blocks.seek(SeekFrom::Current(-1)).is_err());
    }

    fn track(count: u32, start: u64) -> Track {
        Track {
            meta: TrackMeta::new(TrackKind::Video, Codec::H264, 1000),
            samples: (0..count)
                .map(|n| Sample {
                    offset: start + u64::from(n) * 100,
                    size: 100,
                    dts: i64::from(n) * 1000,
                    cto: 0,
                    dur: 1000,
                    sync: n == 0,
                })
                .collect(),
        }
    }

    #[test]
    fn cuts_on_the_movie_timeline_and_preserves_short_originals() {
        let mut delayed = track(90, 40_000);
        delayed.meta.delay = 250;
        delayed.meta.media_time = 50;
        let mut early = track(120, 200);
        early.meta.kind = TrackKind::Audio;
        early.meta.codec = Codec::Aac;
        let mut tracks = [delayed, early];
        let spans = select(&mut tracks).unwrap();
        assert_eq!(spans, [(200, 1200), (40_000, 41_000)]);
        assert_eq!(tracks[0].samples[9].dur, 800);
        assert_eq!(tracks[1].samples[9].dur, 1000);
        assert_eq!(tracks[1].samples[0].dts, 0);
        let short = track(3, 20);
        let mut copy = [short.clone()];
        assert_eq!(select(&mut copy).unwrap(), [(20, 320)]);
        assert_eq!(copy[0], short);
    }

    #[test]
    fn limits_segments_to_the_initial_ten_seconds() {
        let segments = |times: &[f32]| {
            let mut playlist = m3u8_rs::MediaPlaylist::default();
            for &duration in times {
                playlist.segments.push(m3u8_rs::MediaSegment {
                    duration,
                    ..Default::default()
                });
            }
            first_segments(playlist)
        };
        for (times, count) in [(&[5., 5., 5.][..], 2), (&[4., 4., 4., 4.], 3), (&[3.25], 1)] {
            assert_eq!(segments(times).unwrap().segments.len(), count);
        }
        assert_eq!(segments(&[90.]).unwrap_err(), "SAMPLE_RANGE");
    }

    #[tokio::test]
    async fn budget_is_per_job_and_never_applies_to_normal_downloads() {
        assert!(!enabled());
        let (one, two) = tokio::join!(
            run(async {
                record(CAP as usize).unwrap();
                tokio::task::yield_now().await;
                record(1)
            }),
            run(async {
                assert!(enabled());
                record(64)
            })
        );
        assert_eq!(one, (Err("SAMPLE_SIZE"), CAP + 1));
        assert_eq!(two, (Ok(()), 64));
        assert!(!enabled());
    }
}
