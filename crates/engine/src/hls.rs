//! Finite playlists with clear content or a public AES-128 identity key.
//! Verify every requested byte range and track before publishing the result.
use crate::{
    integration::formats::{Kind, quality_bound},
    net::{self, Result},
    tracks::{self, Operation, Part},
    transfer::{self, Meter, Outcome},
};
use futures_util::StreamExt;
use m3u8_rs::{MasterPlaylist, MediaPlaylist, Playlist};
use reqwest::{Response, Url, header::HeaderMap};
use std::path::{Path, PathBuf};
use tokio::{io::AsyncWriteExt, sync::watch};

const MAX_LIST: usize = 2 * 1024 * 1024;
const MAX_SEGMENTS: usize = 5000;
const MAX_SEGMENT: usize = 64 * 1024 * 1024;
fn parse(bytes: &[u8]) -> Result<Playlist> {
    let text = std::str::from_utf8(bytes).map_err(|_| "HLS")?;
    if !text.trim_start().starts_with("#EXTM3U") {
        return Err("HLS");
    }
    for tag in text.lines().map(str::trim) {
        if tag.starts_with("#EXT-X-SESSION-KEY:")
            || (tag.starts_with("#EXT-X-KEY:")
                && !tag.contains("METHOD=AES-128")
                && tag != "#EXT-X-KEY:METHOD=NONE")
        {
            return Err("PROTECTED");
        }
        if tag.starts_with("#EXT-X-GAP")
            || tag.starts_with("#EXT-X-PART:")
            || tag.starts_with("#EXT-X-SKIP:")
        {
            return Err("HLS_LAYOUT");
        }
    }
    // m3u8-rs 6.0.1 rejects the standard METHOD=NONE without an IV.
    // Normalize only this exact reset tag for the parser. The IV is ignored
    // for NONE and the original tag count is validated below.
    let normalized;
    let input = if text.lines().any(|l| l.trim() == "#EXT-X-KEY:METHOD=NONE") {
        normalized = text
            .lines()
            .map(|l| {
                if l.trim() == "#EXT-X-KEY:METHOD=NONE" {
                    "#EXT-X-KEY:METHOD=NONE,IV=0x0"
                } else {
                    l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        normalized.as_bytes()
    } else {
        bytes
    };
    let parsed = m3u8_rs::parse_playlist_res(input).map_err(|_| "HLS")?;
    if let Playlist::MediaPlaylist(ref playlist) = parsed {
        let listed = text
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
            .count();
        if !playlist.end_list {
            return Err("HLS_LIVE");
        }
        let keys = text
            .lines()
            .filter(|s| s.trim_start().starts_with("#EXT-X-KEY:"))
            .count();
        if keys != playlist.segments.iter().filter(|s| s.key.is_some()).count() {
            return Err("PROTECTED");
        }
        let ranges = text
            .lines()
            .filter(|s| s.trim_start().starts_with("#EXT-X-BYTERANGE:"))
            .count();
        if ranges
            != playlist
                .segments
                .iter()
                .filter(|s| s.byte_range.is_some())
                .count()
        {
            return Err("HLS_LAYOUT");
        }
        if playlist.i_frames_only
            || playlist.segments.is_empty()
            || playlist.segments.len() != listed
            || listed > MAX_SEGMENTS
        {
            return Err("HLS_LAYOUT");
        }
    }
    Ok(parsed)
}
#[derive(Debug, PartialEq, Eq)]
struct Rendition<'a> {
    main: &'a str,
    audio: Option<&'a str>,
}
fn variant<'a>(master: &'a MasterPlaylist, quality: &str) -> Result<Rendition<'a>> {
    if !master.session_key.is_empty() {
        return Err("PROTECTED");
    }
    let only_audio = quality == "Audio";
    let bound = quality_bound(
        quality,
        master
            .variants
            .iter()
            .filter(|v| !v.is_i_frame)
            .map(|v| v.resolution.as_ref().map_or(0, |r| r.height)),
    );
    // Audio-only masters (Mixcloud, some podcasts) have no video ladder. Keep
    // those variants for Auto / resolution picks — same as progressive audio.
    let has_video = master
        .variants
        .iter()
        .any(|v| !v.is_i_frame && v.resolution.as_ref().is_some_and(|r| r.height > 0));
    let mut choices = Vec::new();
    for v in master.variants.iter().filter(|v| !v.is_i_frame) {
        let codecs = v.codecs.as_deref().unwrap_or_default().to_ascii_lowercase();
        let audio_only = !codecs.is_empty()
            && v.resolution.is_none()
            && !codecs.contains(',')
            && ["mp4a", "aac", "ac-3", "opus"]
                .iter()
                .any(|s| codecs.starts_with(s));
        if audio_only && !only_audio && has_video {
            continue;
        }
        let external = if let Some(group) = &v.audio {
            // An audio group without a URI represents in-band audio. A missing
            // group, on the other hand, would leave us with a silent picture.
            let Some(track) = master
                .alternatives
                .iter()
                .filter(|track| {
                    track.media_type == m3u8_rs::AlternativeMediaType::Audio
                        && track.group_id == *group
                })
                .max_by_key(|track| (track.default, track.autoselect))
            else {
                continue;
            };
            track.uri.as_deref()
        } else {
            None
        };
        let height = v.resolution.as_ref().map_or(0, |r| r.height);
        // Mirror progressive selection: never promote above the quality bound.
        if !only_audio && height > 0 && !bound.allows(height) {
            continue;
        }
        let (within, resolution) = bound.rank(height);
        let choice = if only_audio {
            Rendition {
                main: external.unwrap_or(&v.uri),
                audio: None,
            }
        } else {
            Rendition {
                main: &v.uri,
                audio: external,
            }
        };
        let preferred = if only_audio {
            audio_only || external.is_some()
        } else {
            within
        };
        let resolution = if only_audio || !within {
            u64::MAX - height
        } else {
            resolution
        };
        choices.push(((preferred, resolution, v.bandwidth), choice));
    }
    choices
        .into_iter()
        .max_by_key(|(rank, _)| *rank)
        .map(|(_, c)| c)
        .ok_or(if only_audio {
            "NO_AUDIO"
        } else if !matches!(bound, crate::integration::formats::QualityBound::Auto) {
            "FORMAT"
        } else {
            "HLS_LAYOUT"
        })
}
fn join(base: &Url, uri: &str) -> Result<Url> {
    if uri.trim().is_empty() {
        return Err("HLS");
    }
    let u = base.join(uri).map_err(|_| "HLS")?;
    net::validate(&u)?;
    Ok(u)
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Segment {
    url: Url,
    range: Option<(u64, u64)>,
    identity: Option<(Url, [u8; 16])>,
}
fn segment(url: Url, range: Option<m3u8_rs::ByteRange>, last: Option<&Segment>) -> Result<Segment> {
    let range = if let Some(span) = range {
        if span.length == 0 || span.length > MAX_SEGMENT as u64 {
            return Err("HLS_LAYOUT");
        }
        let start = span
            .offset
            .or_else(|| {
                let prev = last.filter(|s| s.url == url)?;
                prev.range?.1.checked_add(1)
            })
            .ok_or("HLS_LAYOUT")?;
        Some((
            start,
            start.checked_add(span.length - 1).ok_or("HLS_LAYOUT")?,
        ))
    } else {
        None
    };
    Ok(Segment {
        url,
        range,
        identity: None,
    })
}
fn plan(base: &Url, media: MediaPlaylist) -> Result<(Option<Segment>, Vec<Segment>)> {
    let mut init = None;
    let mut list = Vec::with_capacity(media.segments.len());
    let mut active = None;
    for (index, s) in media.segments.into_iter().enumerate() {
        if let Some(key) = s.key {
            active = match key.method {
                m3u8_rs::KeyMethod::None => None,
                m3u8_rs::KeyMethod::AES128
                    if key.keyformat.as_deref().is_none_or(|f| f == "identity")
                        && key.keyformatversions.as_deref().is_none_or(|v| v == "1") =>
                {
                    let uri = join(base, key.uri.as_deref().ok_or("PROTECTED")?)?;
                    if uri.origin() != base.origin() {
                        return Err("PROTECTED");
                    }
                    let iv = key
                        .iv
                        .as_deref()
                        .map(|raw| {
                            let hex = raw
                                .strip_prefix("0x")
                                .or_else(|| raw.strip_prefix("0X"))
                                .ok_or("HLS")?;
                            if !matches!(hex.len(), 1..=32)
                                || !hex.bytes().all(|c| c.is_ascii_hexdigit())
                            {
                                return Err("HLS");
                            }
                            u128::from_str_radix(hex, 16)
                                .map(u128::to_be_bytes)
                                .map_err(|_| "HLS")
                        })
                        .transpose()?;
                    Some((uri, iv))
                }
                _ => return Err("PROTECTED"),
            }
        }
        if !s.duration.is_finite() || s.duration <= 0. {
            return Err("HLS_LAYOUT");
        }
        // TED (and similar) stitch an intro bumper with EXT-X-DISCONTINUITY
        // before the talk. MPEG-TS remux tolerates that cut; a changed fMP4
        // init mid-list is still rejected when the MAP URI/range differs.
        if let Some(map) = s.map {
            let next = segment(join(base, &map.uri)?, map.byte_range, None)?;
            if !list.is_empty() && init.as_ref() != Some(&next) {
                return Err("HLS_LAYOUT");
            }
            init = Some(next);
        }
        let mut item = segment(join(base, &s.uri)?, s.byte_range, list.last())?;
        if let Some((uri, iv)) = &active {
            if init.is_some() || item.range.is_some() {
                return Err("HLS_LAYOUT");
            }
            let sequence = media
                .media_sequence
                .checked_add(index as u64)
                .ok_or("HLS")?;
            item.identity = Some((
                uri.clone(),
                iv.unwrap_or_else(|| u128::from(sequence).to_be_bytes()),
            ));
        }
        list.push(item);
    }
    Ok((init, list))
}
fn valid_range(raw: &str, start: u64, end: u64) -> bool {
    let Some((range, total)) = raw.strip_prefix("bytes ").and_then(|p| p.split_once('/')) else {
        return false;
    };
    range == format!("{start}-{end}")
        && (total == "*" || total.parse::<u64>().is_ok_and(|size| size > end))
}
async fn read_segment(
    client: &reqwest::Client,
    base: &Url,
    seg: Segment,
    extra: &HeaderMap,
) -> Result<Vec<u8>> {
    let mut url = seg.url;
    let mut headers = extra.clone();
    if let Some((start, end)) = seg.range {
        headers.insert(
            reqwest::header::RANGE,
            format!("bytes={start}-{end}")
                .parse()
                .map_err(|_| "HLS_LAYOUT")?,
        );
    }
    for _ in 0..=4 {
        let other;
        let client = if url.origin() == base.origin() {
            client
        } else {
            other = net::client(&url, 120, false).await?;
            &other
        };
        let res = net::get_with_headers(client, &url, false, headers.clone()).await?;
        if res.status().is_redirection() {
            let location = res
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|s| s.to_str().ok())
                .ok_or("REDIRECT")?;
            url = join(&url, location)?;
            continue;
        }
        if let Some((start, end)) = seg.range {
            if res.status().as_u16() != 206 {
                net::status(res.status().as_u16())?;
                return Err("HLS_SEGMENT");
            }
            if !res
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|s| valid_range(s, start, end))
            {
                return Err("HLS_SEGMENT");
            }
            let size = (end - start + 1) as usize;
            #[cfg(test)]
            if crate::sample::enabled() {
                let bytes = crate::sample::body(res, size).await?;
                return (bytes.len() == size).then_some(bytes).ok_or("SIZE");
            }
            let data = net::bounded_body(res, size).await?;
            if data.len() != size {
                return Err("SIZE");
            }
            return Ok(data);
        }
        #[cfg(test)]
        if crate::sample::enabled() {
            net::status(res.status().as_u16())?;
            return crate::sample::body(res, MAX_SEGMENT).await;
        }
        return net::body(res, MAX_SEGMENT).await;
    }
    Err("REDIRECT")
}
fn packet(data: &[u8], mp4: bool) -> bool {
    if mp4 {
        data.len() >= 16
            && matches!(
                data.get(4..8),
                Some(b"moof" | b"styp" | b"sidx" | b"emsg" | b"prft")
            )
            && data.windows(4).any(|s| s == b"moof")
            && data.windows(4).any(|s| s == b"mdat")
    } else {
        data.len() >= 376
            && data.len().is_multiple_of(188)
            && data.as_chunks::<188>().0.iter().all(|p| p[0] == 0x47)
    }
}
async fn media_list(
    mut res: Response,
    mut base: Url,
    quality: &str,
) -> Result<(Url, MediaPlaylist, Option<Url>)> {
    let mut audio = None;
    for depth in 0..=2 {
        (res, base) = transfer::follow(res, base, true, false).await?;
        let bytes = net::body(res, MAX_LIST).await?;
        match parse(&bytes)? {
            Playlist::MasterPlaylist(master) => {
                if depth == 2 {
                    return Err("HLS_LAYOUT");
                }
                let rendition = variant(&master, quality)?;
                if let Some(uri) = rendition.audio {
                    if audio.is_some() {
                        return Err("HLS_LAYOUT");
                    }
                    audio = Some(join(&base, uri)?);
                }
                base = join(&base, rendition.main)?;
                res = net::get(&base, false).await?;
            }
            Playlist::MediaPlaylist(media) => return Ok((base, media, audio)),
        }
    }
    Err("HLS_LAYOUT")
}

fn exact_bytes(init: Option<&Segment>, segments: &[Segment]) -> Option<u64> {
    let mut sum = 0u64;
    for seg in init.into_iter().chain(segments.iter()) {
        let (start, end) = seg.range?;
        sum = sum.checked_add(end - start + 1)?;
    }
    Some(sum)
}

/// Publish downloaded bytes plus a size guess so the UI percent can move.
/// `prior` is bytes already expected from earlier stages (e.g. video before audio).
fn publish_hls(tx: &watch::Sender<Meter>, done: u64, prior: u64, stage_est: Option<u64>) {
    let total = stage_est.map(|n| prior.saturating_add(n.max(done.saturating_sub(prior))));
    tx.send_replace((done, total.filter(|n| *n > 0)));
}

async fn stage(
    dir: &Path,
    base: Url,
    media: MediaPlaylist,
    tx: &watch::Sender<Meter>,
    done: &mut u64,
    prior_expected: u64,
    extra: &HeaderMap,
) -> Result<(Part, u64)> {
    #[cfg(test)]
    let media = if crate::sample::enabled() {
        crate::sample::first_segments(media)?
    } else {
        media
    };
    let (init, segments) = plan(&base, media)?;
    let is_mp4 = init.is_some();
    let items: u64 = (init.is_some() as u64) + segments.len() as u64;
    let exact = exact_bytes(init.as_ref(), &segments);
    let stage_start = *done;
    let mut part = Part::new(dir).await?;
    let client = net::client(&base, 120, false).await?;
    let mut cached: Option<(Url, zeroize::Zeroizing<Vec<u8>>)> = None;
    let mut completed = 0u64;
    // Fetch several segments ahead, but consume them strictly in playlist order.
    // `buffered` is polled by this task, so pause, cancel and the proxy still apply.
    let mut fetched = futures_util::stream::iter(init.into_iter().chain(segments))
        .map(|mut item| {
            let identity = item.identity.take();
            let (client, base) = (&client, &base);
            async move { (identity, read_segment(client, base, item, extra).await) }
        })
        .buffered(crate::fast::connections().max(1))
        .enumerate();
    while let Some((i, (identity, bytes))) = fetched.next().await {
        let mut bytes = bytes?;
        if let Some((uri, iv)) = identity {
            if cached.as_ref().is_none_or(|(u, _)| *u != uri) {
                // No credentials, cross-origin redirects or persistent key storage.
                let response = net::get_with(&client, &uri, false).await?;
                let raw = zeroize::Zeroizing::new(net::body(response, 16).await?);
                if raw.len() != 16 {
                    return Err("PROTECTED");
                }
                cached = Some((uri, raw));
            }
            let key = cached
                .as_ref()
                .ok_or("PROTECTED")?
                .1
                .as_slice()
                .try_into()
                .map_err(|_| "PROTECTED")?;
            bytes = telluride::download::fragments::decrypt_aes128_cbc(bytes, key, &iv)
                .map_err(|_| "HLS_SEGMENT")?;
        }
        if is_mp4 && i == 0 {
            if bytes.get(4..8) != Some(b"ftyp") || !bytes.windows(4).any(|p| p == b"moov") {
                return Err("HLS_LAYOUT");
            }
            if bytes
                .windows(4)
                .any(|p| matches!(p, b"pssh" | b"encv" | b"enca"))
            {
                return Err("PROTECTED");
            }
        } else if !packet(&bytes, is_mp4) {
            return Err("HLS_SEGMENT");
        }
        *done += bytes.len() as u64;
        if *done > transfer::MAX {
            return Err("LIMIT");
        }
        completed += 1;
        part.file.write_all(&bytes).await.map_err(|_| "IO")?;
        let stage_done = *done - stage_start;
        let stage_est = exact.or_else(|| {
            (completed > 0 && items > 0).then(|| stage_done.saturating_mul(items) / completed)
        });
        publish_hls(tx, *done, prior_expected, stage_est);
    }
    part.file.flush().await.map_err(|_| "IO")?;
    let out = if is_mp4 {
        part
    } else {
        tracks::process(dir, part, Operation::Transport).await?.0
    };
    #[cfg(test)]
    if crate::sample::enabled() {
        let out = crate::sample::trim(dir, out).await?;
        return Ok((out, *done - stage_start));
    }
    Ok((out, *done - stage_start))
}

pub async fn pair(
    dir: &Path,
    name: &str,
    video: &Url,
    audio: &Url,
    tx: &watch::Sender<Meter>,
) -> Outcome {
    let (video_url, video_list, _) =
        media_list(net::get(video, false).await?, video.clone(), "Auto").await?;
    let (audio_url, audio_list, _) =
        media_list(net::get(audio, false).await?, audio.clone(), "Audio").await?;
    let mut done = 0;
    let none = HeaderMap::new();
    let (video, video_size) = stage(dir, video_url, video_list, tx, &mut done, 0, &none).await?;
    let (audio, _) = stage(dir, audio_url, audio_list, tx, &mut done, video_size, &none).await?;
    let (out, ext) = tracks::process(dir, video, Operation::Merge(audio)).await?;
    out.finish(dir, name, ext, tx).await
}
#[allow(clippy::too_many_arguments)]
pub async fn download(
    response: Response,
    base: Url,
    dir: PathBuf,
    name: String,
    quality: &str,
    kind: Option<Kind>,
    tx: watch::Sender<Meter>,
    extra: HeaderMap,
) -> Outcome {
    let only_audio = quality == "Audio" || kind == Some(Kind::Audio);
    let quality = if only_audio { "Audio" } else { quality };
    let (base, media, audio) = media_list(response, base, quality).await?;
    let mut done = 0;
    let (raw, main_size) = stage(&dir, base, media, &tx, &mut done, 0, &extra).await?;
    let (out, ext) = if let Some(url) = audio {
        let (audio_url, audio_list, _) =
            media_list(net::get(&url, false).await?, url, "Audio").await?;
        let (audio, _) = stage(
            &dir, audio_url, audio_list, &tx, &mut done, main_size, &extra,
        )
        .await?;
        tracks::process(&dir, raw, Operation::Merge(audio)).await?
    } else if only_audio {
        tracks::process(&dir, raw, Operation::Audio).await?
    } else {
        if let Some(kind) = kind {
            tracks::verify(&raw.file, kind).await?;
        }
        (raw, "mp4")
    };
    out.finish(&dir, &name, ext, &tx).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finite_only_and_reject_drm() {
        assert_eq!(
            parse(b"#EXTM3U\n#EXT-X-TARGETDURATION:5\n#EXTINF:5,\na.ts\n").err(),
            Some("HLS_LIVE")
        );
        assert_eq!(
            parse(b"#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"key\"\n").err(),
            Some("PROTECTED")
        );
        let u = Url::parse("https://example.org/v/a/list.m3u8").unwrap();
        assert_eq!(join(&u, "../b.ts").unwrap().path(), "/v/b.ts");
        assert!(join(&u, "https://127.0.0.1/a").is_err());
        let mut packet_data = vec![0u8; 376];
        packet_data[0] = 0x47;
        packet_data[188] = 0x47;
        assert!(packet(&packet_data, false));
        assert!(!packet(&packet_data[..375], false));
    }
    #[test]
    fn quality_cap() {
        let Playlist::MasterPlaylist(master)=parse(b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=400000,RESOLUTION=640x360\n360.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=1280x720\n720.m3u8\n").unwrap() else{panic!()};
        assert_eq!(variant(&master, "480p").unwrap().main, "360.m3u8");
        assert_eq!(variant(&master, "Auto").unwrap().main, "720.m3u8");
        // Missing 1080p rung → best below 1080, not failure.
        assert_eq!(variant(&master, "1080p").unwrap().main, "720.m3u8");
        // Taller-only ladder cannot satisfy a below-1080 fallback.
        let Playlist::MasterPlaylist(tall) =
            parse(b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=3840x2160\n4k.m3u8\n")
                .unwrap()
        else {
            panic!()
        };
        assert_eq!(variant(&tall, "1080p").err(), Some("FORMAT"));
    }

    fn planned(body: &str) -> Result<(Option<Segment>, Vec<Segment>)> {
        let src =
            format!("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:5\n{body}\n#EXT-X-ENDLIST\n");
        let Playlist::MediaPlaylist(list) = parse(src.as_bytes())? else {
            return Err("HLS");
        };
        plan(
            &Url::parse("https://cdn.example/channel/main.m3u8").unwrap(),
            list,
        )
    }

    #[test]
    fn byte_ranges_are_contiguous_only_on_the_same_resource() {
        let (init,segs)=planned("#EXT-X-MAP:URI=\"v.mp4\",BYTERANGE=\"20@0\"\n#EXTINF:2,\n#EXT-X-BYTERANGE:50@20\nv.mp4\n#EXTINF:2,\n#EXT-X-BYTERANGE:10\nv.mp4").unwrap();
        assert_eq!(init.unwrap().range, Some((0, 19)));
        assert_eq!(segs[0].range, Some((20, 69)));
        assert_eq!(segs[1].range, Some((70, 79)));
        for body in [
            "#EXTINF:2,\n#EXT-X-BYTERANGE:20\nx.mp4",
            "#EXTINF:2,\n#EXT-X-BYTERANGE:20@0\nx.mp4\n#EXTINF:2,\n#EXT-X-BYTERANGE:15\ny.mp4",
            "#EXTINF:2,\n#EXT-X-BYTERANGE:12@18446744073709551615\nx.mp4",
            "#EXTINF:2,\n#EXT-X-BYTERANGE:0@0\nx.mp4",
        ] {
            assert_eq!(planned(body).unwrap_err(), "HLS_LAYOUT");
        }
        assert!(valid_range("bytes 20-69/120", 20, 69));
        assert!(valid_range("bytes 20-69/*", 20, 69));
        for bad in [
            "bytes 21-69/120",
            "bytes 20-69/68",
            "bytes 20-70/120",
            "bytes 20-69",
            "bytes 20-69/abc",
        ] {
            assert!(!valid_range(bad, 20, 69));
        }
    }

    #[test]
    fn identity_keys_rotate_and_can_be_reset() {
        let (_, segs) = planned(
            r#"#EXT-X-MEDIA-SEQUENCE:99
#EXT-X-KEY:METHOD=AES-128,URI="key-A",KEYFORMAT="identity"
#EXTINF:2,
a.ts
#EXTINF:2,
b.ts
#EXT-X-KEY:METHOD=AES-128,URI="key-B",IV=0xDEAD
#EXTINF:3,
c.ts
#EXT-X-KEY:METHOD=NONE
#EXTINF:2,
d.ts"#,
        )
        .unwrap();
        for (index, name, iv) in [
            (0, "key-A", 99u128),
            (1, "key-A", 100),
            (2, "key-B", 0xdead),
        ] {
            let (url, actual) = segs[index].identity.as_ref().unwrap();
            assert_eq!(url.path(), format!("/channel/{name}"));
            assert_eq!(*actual, iv.to_be_bytes());
        }
        assert!(segs[3].identity.is_none());
    }

    #[test]
    fn reject_nonpublic_or_protected_playlists() {
        for tag in [
            r#"#EXT-X-SESSION-KEY:METHOD=AES-128,URI="key""#,
            r#"#EXT-X-KEY:METHOD=AES-128,URI="https://other.example/key""#,
            r#"#EXT-X-KEY:METHOD=AES-128,URI="key",KEYFORMAT="com.apple.streamingkeydelivery""#,
            r#"#EXT-X-KEY:METHOD=SAMPLE-AES,URI="key""#,
            r#"#EXT-X-KEY:METHOD=AES-128,URI="key",KEYFORMATVERSIONS="2""#,
        ] {
            assert_eq!(
                planned(&format!("{tag}\n#EXTINF:2,\na.ts")).unwrap_err(),
                "PROTECTED"
            );
        }
        assert_eq!(
            planned("#EXT-X-GAP\n#EXTINF:2,\na.ts").unwrap_err(),
            "HLS_LAYOUT"
        );
    }

    #[test]
    fn ted_style_intro_discontinuity_is_allowed() {
        let (_, segs) = planned(
            r#"#EXT-X-MEDIA-SEQUENCE:1
#EXTINF:6.5,
https://cdn.example/intro/segment-1.ts
#EXT-X-DISCONTINUITY
#EXTINF:9.0,
https://cdn.example/talk/segment-1.ts
#EXTINF:7.9,
https://cdn.example/talk/segment-2.ts"#,
        )
        .unwrap();
        assert_eq!(segs.len(), 3);
        assert!(segs[0].url.path().contains("/intro/"));
        assert!(segs[1].url.path().contains("/talk/"));
    }

    #[test]
    fn choose_the_correct_audio_group_and_default_language() {
        let Playlist::MasterPlaylist(master) = parse(
            br#"#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="other",DEFAULT=YES,NAME="other",URI="other.m3u8"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="main",DEFAULT=NO,NAME="Dub",URI="dub.m3u8"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="main",DEFAULT=YES,NAME="Original",URI="original.m3u8"
#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=1280x720,AUDIO="main"
video.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=1800000,RESOLUTION=1920x1080,AUDIO="missing"
silent.m3u8
"#,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(
            variant(&master, "Auto").unwrap(),
            Rendition {
                main: "video.m3u8",
                audio: Some("original.m3u8")
            }
        );
        assert_eq!(
            variant(&master, "Audio").unwrap(),
            Rendition {
                main: "original.m3u8",
                audio: None
            }
        );
    }

    #[test]
    fn audio_only_master_accepts_auto() {
        let Playlist::MasterPlaylist(master) = parse(
            br#"#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS="mp4a.40.2"
lo.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=256000,CODECS="mp4a.40.2"
hi.m3u8
"#,
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(variant(&master, "Auto").unwrap().main, "hi.m3u8");
        assert_eq!(variant(&master, "Audio").unwrap().main, "hi.m3u8");
        assert_eq!(variant(&master, "1080p").unwrap().main, "hi.m3u8");
    }
}
