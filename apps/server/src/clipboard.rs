//! Reads the OS clipboard in app mode so the web UI can paste without WebKit's
//! extra "Paste" confirmation on `navigator.clipboard.readText()`.
use arboard::Clipboard;

/// Desktop / laptop only — phones keep the browser clipboard path.
pub const fn supported() -> bool {
    !cfg!(any(target_os = "ios", target_os = "android"))
}

/// Soft cap: URL lists and cookie pastes stay well under this.
const MAX_CHARS: usize = 100_000;

/// Plain text from the system clipboard, or a stable error code.
pub fn read_text() -> Result<String, &'static str> {
    if !supported() {
        return Err("UNSUPPORTED");
    }
    let mut cb = Clipboard::new().map_err(|_| "CLIPBOARD")?;
    match cb.get_text() {
        Ok(text) if text.chars().count() > MAX_CHARS => Err("CLIPBOARD_LIMIT"),
        Ok(text) => Ok(text),
        // Empty / non-text clipboard is not a failure for the paste button.
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        Err(_) => Err("CLIPBOARD"),
    }
}
