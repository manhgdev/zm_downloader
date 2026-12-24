// Only derive a local extension from a recognized media signature. A filename
// alone must never turn an HTML login page or a JSON error into a completed job.
pub fn extension(data: &[u8], mime: &str, hint: &str) -> Result<&'static str, &'static str> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if !mime.is_empty()
        && mime != "application/octet-stream"
        && mime != "binary/octet-stream"
        && mime != "application/ogg"
        && !["image/", "audio/", "video/"]
            .iter()
            .any(|prefix| mime.starts_with(prefix))
    {
        return Err("FORMAT");
    }
    let ext = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        "gif"
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        "webp"
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WAVE") {
        "wav"
    } else if data.starts_with(b"fLaC") {
        "flac"
    } else if data.starts_with(b"OggS") {
        "ogg"
    } else if data.starts_with(b"ID3")
        || (data.len() >= 4 && data[0] == 0xff && data[1] & 0xe6 == 0xe2)
    {
        "mp3"
    } else if data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) && data.windows(4).any(|w| w == b"webm") {
        "webm"
    } else if data.len() >= 12 && data.get(4..8) == Some(b"ftyp") {
        match &data[8..12] {
            b"qt  " => "mov",
            b"M4A " | b"M4B " => "m4a",
            b"avif" | b"avis" | b"heic" | b"mif1" => return Err("FORMAT"),
            _ if mime == "audio/mp4" || hint.eq_ignore_ascii_case("m4a") => "m4a",
            _ => "mp4",
        }
    } else {
        return Err("FORMAT");
    };
    Ok(ext)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_error_documents() {
        for data in [b"<html>oops".as_slice(), b"{\"error\":1}", b"MZfake"] {
            assert_eq!(
                extension(data, "application/octet-stream", "mp4"),
                Err("FORMAT")
            );
        }
        assert_eq!(
            extension(b"\x89PNG\r\n\x1a\n", "text/html", "png"),
            Err("FORMAT")
        );
    }
    #[test]
    fn signatures_override_paths() {
        assert_eq!(
            extension(b"\x89PNG\r\n\x1a\n", "image/png; charset=binary", ""),
            Ok("png")
        );
        assert_eq!(
            extension(b"RIFF1234WEBP", "application/octet-stream", "exe"),
            Ok("webp")
        );
    }
}
