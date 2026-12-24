use url::Url;
pub mod source;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Queued,
    Running,
    Paused,
    Done,
    Failed(&'static str),
    Cancelled,
}
#[derive(Clone)]
pub struct Job {
    pub id: usize,
    pub title: String,
    pub quality: &'static str,
    pub route: source::Route,
    pub source: String,
    pub url: Url,
    pub state: State,
    pub bytes: u64,
    pub total: Option<u64>,
    pub speed: u64,
}
pub fn parse(input: &str) -> Result<Url, &'static str> {
    let mut u = Url::parse(input.trim()).map_err(|_| "URL")?;
    if !matches!(u.scheme(), "https" | "http")
        || u.host().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.as_str().len() > 8192
    {
        return Err("URL");
    }
    u.set_fragment(None);
    Ok(u)
}
