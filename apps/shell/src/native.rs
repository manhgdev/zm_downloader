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

#[tauri::command]
pub async fn native_drag(
    window: tauri::WebviewWindow,
    bridge: tauri::State<'_, Bridge>,
    ids: Vec<usize>,
) -> Result<(), String> {
    check(&window, &bridge)?;
    let paths = bridge.files.paths(&ids).map_err(str::to_string)?;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let (send, receive) = tokio::sync::oneshot::channel();
        let handle = window.clone();
        window
            .run_on_main_thread(move || {
                let result = drag::start_drag(
                    &handle,
                    drag::DragItem::Files(paths),
                    drag::Image::Raw(include_bytes!("../icons/icon.png").to_vec()),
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
        let _ = paths;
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
}
