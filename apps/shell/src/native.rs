use tauri_plugin_opener::OpenerExt;

pub struct Bridge {
    pub origin: String,
    pub files: zm_server::NativeFiles,
}

fn check(window: &tauri::WebviewWindow, bridge: &Bridge) -> Result<(), String> {
    let url = window.url().map_err(|e| e.to_string())?;
    if window.label() != "main" || url.origin().ascii_serialization() != bridge.origin {
        return Err("ACCESS".into());
    }
    Ok(())
}

fn public_url(raw: &str) -> Result<tauri::Url, String> {
    let url = tauri::Url::parse(raw).map_err(|_| "URL")?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("URL".into());
    }
    Ok(url)
}

#[tauri::command]
pub async fn open_external(
    window: tauri::WebviewWindow,
    bridge: tauri::State<'_, Bridge>,
    url: String,
) -> Result<(), String> {
    check(&window, &bridge)?;
    window
        .opener()
        .open_url(public_url(&url)?.as_str(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn drag_thumbnail(path: &std::path::Path) -> Option<Vec<u8>> {
    use objc2::{AnyThread, rc::Retained, runtime::AnyObject};
    use objc2_app_kit::{
        NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSBitmapImageRepPropertyKey,
        NSCalibratedRGBColorSpace, NSCompositingOperation, NSGraphicsContext, NSImage,
    };
    use objc2_foundation::{NSData, NSDictionary, NSPoint, NSRect, NSSize};

    let bytes = std::fs::read(path).ok()?;
    let data = NSData::from_vec(bytes);
    let img = NSImage::initWithData(NSImage::alloc(), &data)?;
    let size = img.size();
    if !size.width.is_finite()
        || !size.height.is_finite()
        || size.width <= 0.0
        || size.height <= 0.0
    {
        return None;
    }
    const MAX_W: f64 = 160.0;
    const MAX_H: f64 = 120.0;
    let scale = (MAX_W / size.width).min(MAX_H / size.height);
    let w = (size.width * scale).round().clamp(1.0, MAX_W);
    let h = (size.height * scale).round().clamp(1.0, MAX_H);
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            w as isize,
            h as isize,
            8,
            4,
            true,
            false,
            NSCalibratedRGBColorSpace,
            0,
            0,
        )
    }?;
    let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&ctx));
    let rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(w, h));
    let radius = (w.min(h) * 0.1).min(8.0);
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).addClip();
    img.drawInRect_fromRect_operation_fraction(
        rect,
        NSRect::new(NSPoint::new(0.0, 0.0), size),
        NSCompositingOperation::SourceOver,
        1.0,
    );
    ctx.flushGraphics();
    NSGraphicsContext::restoreGraphicsState_class();
    let props: Retained<NSDictionary<NSBitmapImageRepPropertyKey, AnyObject>> = NSDictionary::new();
    let png =
        unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &props) }?;
    Some(png.to_vec())
}

#[tauri::command]
pub async fn native_drag(
    window: tauri::WebviewWindow,
    bridge: tauri::State<'_, Bridge>,
    ids: Vec<usize>,
) -> Result<(), String> {
    check(&window, &bridge)?;
    let paths = bridge.files.paths(&ids).map_err(str::to_string)?;
    let thumb = bridge.files.thumb_path(ids[0]);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let (send, receive) = tokio::sync::oneshot::channel();
        let handle = window.clone();
        window
            .run_on_main_thread(move || {
                #[cfg(target_os = "macos")]
                let preview = thumb
                    .as_deref()
                    .and_then(drag_thumbnail)
                    .unwrap_or_else(|| include_bytes!("../icons/icon.png").to_vec());
                #[cfg(not(target_os = "macos"))]
                let preview = {
                    let _ = thumb;
                    include_bytes!("../icons/icon.png").to_vec()
                };
                let result = drag::start_drag(
                    &handle,
                    drag::DragItem::Files(paths),
                    drag::Image::Raw(preview),
                    |_, _| {},
                    drag::Options::default(),
                )
                .map_err(|e| e.to_string());
                let _ = send.send(result);
            })
            .map_err(|e| e.to_string())?;
        receive.await.map_err(|e| e.to_string())?
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (paths, thumb);
        Err("UNSUPPORTED".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_links_allow_only_web_urls() {
        for url in [
            "https://www.youtube.com/watch?v=test",
            "https://www.tiktok.com/@x/video/1",
            "https://vimeo.com/1",
        ] {
            assert!(public_url(url).is_ok());
        }
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://u:p@example.org",
            "invalid",
        ] {
            assert!(public_url(url).is_err());
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn drag_thumbnail_scales_valid_image_and_rejects_garbage() {
        let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("icons/icon.png");
        let png = drag_thumbnail(&icon).expect("valid thumbnail png");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        // Width/height in PNG IHDR (big-endian u32 at offsets 16..24).
        let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
        assert!(w > 0 && w <= 160 && h > 0 && h <= 120, "{w}x{h}");
        let bad = std::env::temp_dir().join(format!("zm-bad-thumb-{}.jpg", std::process::id()));
        std::fs::write(&bad, b"not an image").unwrap();
        assert!(drag_thumbnail(&bad).is_none());
        let _ = std::fs::remove_file(&bad);
    }
}
