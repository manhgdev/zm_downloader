//! Job store plus the worker that drives `zm-engine` transfers. Every job is recorded in
//! `library.json`, so the list survives a restart: finished downloads come back as they were and
//! transfers that were still running come back as `INTERRUPTED` (retry resumes from scratch).
use crate::{collection_export::Export, config::Config};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{oneshot, watch};
use zm_core::{Job, State, source::Route};
use zm_engine::{
    auth,
    integration::Provider,
    net::{self, Proxy},
    transfer::{self, Control, Meter},
};

pub struct Entry {
    export: Option<Export>,
    pub job: Job,
    pub owner: String,
    pub ip: IpAddr,
    pub provider: Option<Provider>,
    pub proxy: Option<Proxy>,
    pub ctl: watch::Sender<Control>,
    pub file: Option<PathBuf>,
    pub thumb: Option<String>,
    pub created: u64,
    pub finished: Option<Instant>,
    /// Bumped on every (re)start so a stale worker never overwrites a newer run.
    pub run: u64,
    /// Moved ahead of the normal queue by the user.
    pub priority: bool,
    /// Place in the normal queue (creation / retry order).
    pub seq: u64,
    /// Place among prioritized jobs (the order they were prioritized in).
    pub pseq: u64,
    /// Present while the job waits for a transfer slot; the scheduler fires it to start the job.
    pub wake: Option<oneshot::Sender<()>>,
    /// True once the scheduler granted a slot to the current run.
    pub holding: bool,
    /// `job.title` is the real title (given by Discover, looked up or taken from the finished
    /// file), not the placeholder made from the link.
    pub titled: bool,
    /// A title lookup is in flight.
    pub resolving: bool,
}

impl Entry {
    /// A finished job keeps the real title it already has; only a placeholder falls back to the
    /// name of the file the engine wrote.
    fn settle_title(&mut self, stem: Option<&str>) {
        if !self.titled
            && let Some(stem) = stem
        {
            self.job.title = clean_title(stem);
        }
        self.titled = true;
    }
    /// Sort key of a waiting job: prioritized first, then first come first served.
    fn rank(&self) -> (u8, u64) {
        if self.priority {
            (0, self.pseq)
        } else {
            (1, self.seq)
        }
    }
}

#[derive(Default)]
struct Inner {
    jobs: HashMap<usize, Entry>,
    next: usize,
    hits: HashMap<IpAddr, VecDeque<Instant>>,
    discover: HashMap<IpAddr, VecDeque<Instant>>,
    /// Transfer slots handed out and not yet returned.
    running: usize,
    seq: u64,
}

pub struct Store {
    pub cfg: Config,
    inner: Mutex<Inner>,
    /// Platform session cookies (local/app mode only). `None` on a public server.
    cookies: Mutex<Option<auth::Store>>,
}

/// What a worker needs while its job waits in the queue.
struct Waiting {
    run: u64,
    ctl_rx: watch::Receiver<Control>,
    wake_rx: oneshot::Receiver<()>,
}

/// A transfer slot; handing it back (on drop) lets the scheduler start the next queued job.
struct Slot {
    store: Arc<Store>,
    id: usize,
    run: u64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut g = self.store.lock();
        g.running = g.running.saturating_sub(1);
        if let Some(e) = g.jobs.get_mut(&self.id).filter(|e| e.run == self.run) {
            e.holding = false;
        }
        self.store.dispatch(&mut g);
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
fn open(s: State) -> bool {
    matches!(s, State::Queued | State::Running | State::Paused)
}

/// What a visitor asked for.
pub struct NewJob {
    pub export: Option<Export>,
    pub url: url::Url,
    pub quality: &'static str,
    pub route: Route,
    pub provider: Option<Provider>,
    pub proxy: Option<Proxy>,
    /// Title already known to the caller (a Discover result); skips the lookup.
    pub title: Option<String>,
}

/// Snapshot of one job as exposed through the API.
pub struct View {
    pub job: Job,
    pub file: Option<PathBuf>,
    pub thumb: Option<String>,
    pub created: u64,
    pub expires: Option<u64>,
    pub priority: bool,
    /// 1-based place among this visitor's waiting jobs (`None` unless the job waits for a slot).
    pub queue_pos: Option<usize>,
}

const LIBRARY: &str = "library.json";
/// Longest title kept for a job.
const TITLE_CHARS: usize = 160;
use zm_engine::integration::formats::QUALITY as QUALITIES;

/// A job as stored in `library.json`.
#[derive(Serialize, Deserialize)]
struct Saved {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    export: Option<Export>,
    /// `done`, `failed`, `cancelled` or `open` (queued / running / paused when the app stopped).
    #[serde(default = "done")]
    state: String,
    #[serde(default)]
    code: Option<String>,
    id: usize,
    owner: String,
    ip: IpAddr,
    url: String,
    title: String,
    quality: String,
    route: String,
    source: String,
    #[serde(default)]
    file: Option<PathBuf>,
    size: u64,
    thumb: Option<String>,
    created: u64,
    finished: u64,
    /// Whether `title` is the real title (older libraries lack this: finished jobs count as titled).
    #[serde(default)]
    titled: bool,
}

fn done() -> String {
    "done".into()
}

/// Error codes come from a small fixed set; keep one `&'static str` per distinct code.
fn intern(code: &str) -> &'static str {
    static CODES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut g = CODES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = g.iter().find(|c| **c == code) {
        return c;
    }
    let c: &'static str = Box::leak(code.to_owned().into_boxed_str());
    g.push(c);
    c
}

impl Saved {
    fn of(e: &Entry) -> Option<Self> {
        let (state, code) = match e.job.state {
            State::Done => ("done", None),
            State::Failed(c) => ("failed", Some(c.to_owned())),
            State::Cancelled => ("cancelled", None),
            State::Queued | State::Running | State::Paused => ("open", None),
        };
        let file = e.file.clone().filter(|_| e.job.state == State::Done);
        if e.job.state == State::Done && file.is_none() {
            return None;
        }
        Some(Self {
            export: e.export.clone(),
            state: state.into(),
            code,
            id: e.job.id,
            owner: e.owner.clone(),
            ip: e.ip,
            url: e.job.url.to_string(),
            title: e.job.title.clone(),
            quality: e.job.quality.into(),
            route: format!("{:?}", e.job.route),
            source: e.job.source.clone(),
            size: e.job.total.unwrap_or(e.job.bytes),
            file,
            thumb: e.thumb.clone(),
            created: e.created,
            titled: e.titled,
            finished: e
                .finished
                .map_or_else(now, |f| now().saturating_sub(f.elapsed().as_secs())),
        })
    }
    fn restore(self) -> Option<Entry> {
        let state = match self.state.as_str() {
            "done" => State::Done,
            "failed" => State::Failed(intern(self.code.as_deref().unwrap_or("ERROR"))),
            "cancelled" => State::Cancelled,
            _ => State::Failed("INTERRUPTED"),
        };
        let file = self.file.filter(|f| state == State::Done && f.is_file());
        if state == State::Done && file.is_none() {
            return None;
        }
        let titled = self.titled || state == State::Done;
        let route = match self.route.as_str() {
            "Native" => Route::Native,
            "Direct" | "HTTPS" => Route::Direct,
            "Autolink" => Route::Autolink,
            _ => Route::Auto,
        };
        Some(Entry {
            export: self.export,
            job: Job {
                id: self.id,
                title: self.title,
                quality: QUALITIES
                    .iter()
                    .find(|q| **q == self.quality)
                    .copied()
                    .unwrap_or("Auto"),
                route,
                source: self.source,
                url: url::Url::parse(&self.url).ok()?,
                state,
                bytes: if file.is_some() { self.size } else { 0 },
                total: file.is_some().then_some(self.size),
                speed: 0,
            },
            owner: self.owner,
            ip: self.ip,
            provider: None,
            proxy: None,
            ctl: watch::channel(Control::Play).0,
            file,
            thumb: self.thumb,
            created: self.created,
            finished: Instant::now()
                .checked_sub(Duration::from_secs(now().saturating_sub(self.finished)))
                .or_else(|| Some(Instant::now())),
            run: 0,
            priority: false,
            seq: 0,
            pseq: 0,
            wake: None,
            holding: false,
            titled,
            resolving: false,
        })
    }
}

/// Reads `library.json` and picks the next job id. Ids never reuse a folder that is already on disk,
/// so removing a job can only delete its own files.
fn load(cfg: &Config) -> (HashMap<usize, Entry>, usize) {
    let saved: Vec<Saved> = std::fs::read(cfg.data_dir.join(LIBRARY))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let mut jobs: HashMap<usize, Entry> = saved
        .into_iter()
        .filter_map(Saved::restore)
        .map(|e| (e.job.id, e))
        .collect();
    // Half-written files of transfers that never finished are of no use.
    let _ = std::fs::remove_dir_all(cfg.data_dir.join(".tmp"));
    for e in jobs.values().filter(|e| e.job.state != State::Done) {
        let _ = std::fs::remove_dir_all(cfg.data_dir.join(e.job.id.to_string()));
    }
    let on_disk = std::fs::read_dir(&cfg.data_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|d| d.file_name().to_str()?.parse::<usize>().ok());
    let top = jobs.keys().copied().chain(on_disk).max().unwrap_or(0);
    if cfg.local {
        // Downloads from before the library existed: adopt the files already in the folder.
        for d in std::fs::read_dir(&cfg.data_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let Some(id) = d.file_name().to_str().and_then(|n| n.parse::<usize>().ok()) else {
                continue;
            };
            if !jobs.contains_key(&id)
                && let Some(e) = adopt(id, &d.path())
            {
                jobs.insert(id, e);
            }
        }
    } else {
        // Shared server: folders of jobs that never finished are leftovers of a crash.
        for d in std::fs::read_dir(&cfg.data_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let id = d.file_name().to_str().and_then(|n| n.parse::<usize>().ok());
            if id.is_some_and(|id| !jobs.contains_key(&id)) {
                let _ = std::fs::remove_dir_all(d.path());
            }
        }
    }
    (jobs, top + 1)
}

fn used<'a>(jobs: impl Iterator<Item = &'a Entry>) -> u64 {
    jobs.filter(|e| e.job.state == State::Done || open(e.job.state))
        .map(|e| e.job.bytes)
        .sum()
}

const MEDIA: [&str; 16] = [
    "mp4", "mkv", "webm", "mov", "m4v", "m4a", "mp3", "ogg", "opus", "wav", "flac", "aac", "jpg",
    "jpeg", "png", "webp",
];

/// Largest media file below `dir` (a job folder holds `<run>/<file>`).
fn media_in(dir: &std::path::Path, depth: u8) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        let found = if p.is_dir() && depth > 0 {
            media_in(&p, depth - 1)
        } else if p
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| MEDIA.contains(&x.to_ascii_lowercase().as_str()))
        {
            Some(p)
        } else {
            None
        };
        if let Some(f) = found {
            let len = std::fs::metadata(&f).map_or(0, |m| m.len());
            if best.as_ref().is_none_or(|(b, _)| len > *b) {
                best = Some((len, f));
            }
        }
    }
    best.map(|(_, f)| f)
}

/// A job folder that `library.json` does not know about (made by an older version).
fn adopt(id: usize, dir: &std::path::Path) -> Option<Entry> {
    let file = media_in(dir, 2)?;
    let meta = std::fs::metadata(&file).ok()?;
    let when = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
        .map_or_else(now, |d| d.as_secs());
    let stem = file.file_stem()?.to_str()?;
    Some(Entry {
        export: None,
        job: Job {
            id,
            title: clean_title(stem),
            quality: "Auto",
            route: Route::Auto,
            source: "local".into(),
            url: url::Url::from_file_path(&file).ok()?,
            state: State::Done,
            bytes: meta.len(),
            total: Some(meta.len()),
            speed: 0,
        },
        owner: "local".into(),
        ip: IpAddr::from([127, 0, 0, 1]),
        provider: None,
        proxy: None,
        ctl: watch::channel(Control::Play).0,
        file: Some(file),
        thumb: None,
        created: when,
        finished: Instant::now().checked_sub(Duration::from_secs(now().saturating_sub(when))),
        run: 0,
        priority: false,
        seq: 0,
        pseq: 0,
        wake: None,
        holding: false,
        titled: true,
        resolving: false,
    })
}

fn unique_path(dir: &std::path::Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let p = std::path::Path::new(file_name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("media");
    let ext = p.extension().and_then(|e| e.to_str());
    for n in 2..=10_000u32 {
        let name = match ext {
            Some(ext) if !ext.is_empty() => format!("{stem} ({n}).{ext}"),
            _ => format!("{stem} ({n})"),
        };
        let next = dir.join(name);
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{stem}-{}", now()))
}

/// Moves a finished staged file into its final folder without overwriting existing files.
fn place_file(
    src: &std::path::Path,
    dir: &std::path::Path,
    preferred: Option<&str>,
) -> std::io::Result<PathBuf> {
    static PLACE: Mutex<()> = Mutex::new(());
    let _guard = PLACE.lock().unwrap_or_else(|e| e.into_inner());
    std::fs::create_dir_all(dir)?;
    let fallback = src
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    let dest = unique_path(dir, preferred.unwrap_or(fallback));
    std::fs::rename(src, &dest)?;
    Ok(dest)
}

const THUMBS: &str = ".thumbs";
const THUMB_EXTS: [&str; 4] = ["jpg", "png", "webp", "gif"];

/// Returns the cached local thumbnail path for `id` when present.
pub(crate) fn thumb_file(data_dir: &std::path::Path, id: usize) -> Option<PathBuf> {
    let dir = data_dir.join(THUMBS);
    THUMB_EXTS
        .iter()
        .map(|ext| dir.join(format!("{id}.{ext}")))
        .find(|p| p.is_file())
}

fn remove_thumbs(data_dir: &std::path::Path, id: usize) {
    let dir = data_dir.join(THUMBS);
    for ext in THUMB_EXTS {
        let _ = std::fs::remove_file(dir.join(format!("{id}.{ext}")));
    }
}

/// Fetches and caches a job's thumbnail image in the background for native drag previews.
fn cache_thumb(data_dir: PathBuf, id: usize, raw_url: String, proxy: Option<Proxy>) {
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    if thumb_file(&data_dir, id).is_some() {
        return;
    }
    handle.spawn(async move {
        static THUMB_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
        let Ok(_permit) = THUMB_SLOTS.acquire().await else {
            return;
        };
        if thumb_file(&data_dir, id).is_some() {
            return;
        }
        let Ok(url) = url::Url::parse(&raw_url) else {
            return;
        };
        if net::validate(&url).is_err() {
            return;
        }
        let fetched = net::with_proxy(proxy, async move {
            let (res, _) = net::public_get(&url).await?;
            net::body(res, 5 * 1024 * 1024).await
        });
        let Ok(Ok(bytes)) = tokio::time::timeout(Duration::from_secs(15), fetched).await else {
            return;
        };
        let Ok(ext) = zm_engine::media::extension(&bytes, "", "") else {
            return;
        };
        if !THUMB_EXTS.contains(&ext) {
            return;
        }
        let dir = data_dir.join(THUMBS);
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let tmp = dir.join(format!("{id}.{ext}.tmp"));
        let dst = dir.join(format!("{id}.{ext}"));
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &dst);
        }
    });
}

/// Removes a job's managed file and any legacy `<id>/` folder inside `data_dir`.
fn cleanup_files(
    data_dir: &std::path::Path,
    id: usize,
    file: Option<&std::path::Path>,
    keep_export: bool,
) {
    remove_thumbs(data_dir, id);
    if !keep_export
        && let Some(path) = file
        && let Some(real) = crate::reveal::inside(data_dir, path)
        && real.is_file()
    {
        let _ = std::fs::remove_file(real);
    }
    let _ = std::fs::remove_dir_all(data_dir.join(id.to_string()));
}

impl Store {
    pub fn new(cfg: Config) -> Arc<Self> {
        let _ = std::fs::create_dir_all(&cfg.data_dir);
        let (jobs, next) = load(&cfg);
        if cfg.local {
            for e in jobs.values().filter(|e| e.job.state == State::Done) {
                if let Some(url) = &e.thumb {
                    cache_thumb(cfg.data_dir.clone(), e.job.id, url.clone(), None);
                }
            }
        }
        let cookies = cfg.local.then(|| auth::Store::load(&cfg.data_dir));
        Arc::new(Self {
            cfg,
            inner: Mutex::new(Inner {
                jobs,
                next,
                ..Default::default()
            }),
            cookies: Mutex::new(cookies),
        })
    }

    /// Snapshot of the local cookie store for outbound transfers (`None` when not local).
    pub fn auth_cookies(&self) -> Option<std::sync::Arc<auth::Store>> {
        self.cookies
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| std::sync::Arc::new(s.clone()))
    }

    pub fn cookie_statuses(&self) -> Result<Vec<auth::DomainStatus>, &'static str> {
        let g = self.cookies.lock().unwrap_or_else(|e| e.into_inner());
        Ok(g.as_ref().ok_or("LOCAL_ONLY")?.statuses())
    }

    pub fn set_cookies(
        &self,
        domain: &str,
        cookies: Vec<auth::Cookie>,
    ) -> Result<(), &'static str> {
        let mut g = self.cookies.lock().unwrap_or_else(|e| e.into_inner());
        g.as_mut().ok_or("LOCAL_ONLY")?.set_domain(domain, cookies)
    }

    pub fn clear_cookies(&self, domain: Option<&str>) -> Result<(), &'static str> {
        let mut g = self.cookies.lock().unwrap_or_else(|e| e.into_inner());
        let store = g.as_mut().ok_or("LOCAL_ONLY")?;
        match domain {
            Some(d) => store.clear_domain(d),
            None => store.clear_all(),
        }
    }
    /// Writes the finished downloads to disk (atomically). Call after any change to them.
    pub(crate) fn persist(&self) {
        static WRITE: Mutex<()> = Mutex::new(());
        let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        let saved: Vec<Saved> = self.lock().jobs.values().filter_map(Saved::of).collect();
        let file = self.cfg.data_dir.join(LIBRARY);
        let tmp = file.with_extension("json.tmp");
        if let Ok(json) = serde_json::to_vec(&saved)
            && std::fs::write(&tmp, json).is_ok()
        {
            let _ = std::fs::rename(&tmp, &file);
        }
    }
    /// Bytes held by every visitor's files plus transfers in progress.
    pub fn used(&self) -> u64 {
        used(self.lock().jobs.values())
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn view(&self, g: &Inner, e: &Entry) -> View {
        let queue_pos = (e.wake.is_some() && e.job.state == State::Queued).then(|| {
            1 + g
                .jobs
                .values()
                .filter(|o| o.owner == e.owner && o.wake.is_some() && o.rank() < e.rank())
                .count()
        });
        View {
            job: e.job.clone(),
            file: e.file.clone(),
            thumb: e.thumb.clone(),
            created: e.created,
            priority: e.priority && queue_pos.is_some(),
            queue_pos,
            expires: e
                .finished
                .zip(self.cfg.ttl)
                .map(|(f, ttl)| now() + ttl.saturating_sub(f.elapsed()).as_secs()),
        }
    }
    pub fn list(&self, owner: &str) -> Vec<View> {
        let g = self.lock();
        let mut v: Vec<_> = g
            .jobs
            .values()
            .filter(|e| e.owner == owner)
            .map(|e| self.view(&g, e))
            .collect();
        v.sort_by_key(|v| std::cmp::Reverse(v.job.id));
        v
    }
    pub fn get(&self, owner: &str, id: usize) -> Option<View> {
        let g = self.lock();
        g.jobs
            .get(&id)
            .filter(|e| e.owner == owner)
            .map(|e| self.view(&g, e))
    }

    /// Rate and quota checks for a new job from `ip`.
    pub fn admit(&self, owner: &str, ip: IpAddr, url: &url::Url) -> Result<(), &'static str> {
        let mut g = self.lock();
        if g.jobs
            .values()
            .any(|e| e.owner == owner && e.job.url == *url && open(e.job.state))
        {
            return Err("DUP");
        }
        if self
            .cfg
            .max_total
            .is_some_and(|max| used(g.jobs.values()) >= max)
        {
            return Err("DISK");
        }
        // Waiting is fine; only an absurdly long queue from one IP is refused.
        let waiting = g
            .jobs
            .values()
            .filter(|e| e.ip == ip && e.wake.is_some())
            .count();
        if waiting >= self.cfg.per_ip_queue {
            return Err("QUEUE_FULL");
        }
        let hour = Duration::from_secs(3600);
        let hits = g.hits.entry(ip).or_default();
        while hits.front().is_some_and(|t| t.elapsed() > hour) {
            hits.pop_front();
        }
        if hits.len() >= self.cfg.per_ip_hourly {
            return Err("RATE");
        }
        hits.push_back(Instant::now());
        Ok(())
    }
    /// Cheap sliding-window limiter for discovery searches (30 per minute).
    pub fn admit_search(&self, ip: IpAddr) -> Result<(), &'static str> {
        let mut g = self.lock();
        let q = g.discover.entry(ip).or_default();
        while q
            .front()
            .is_some_and(|t| t.elapsed() > Duration::from_secs(60))
        {
            q.pop_front();
        }
        if q.len() >= 30 {
            return Err("RATE");
        }
        q.push_back(Instant::now());
        Ok(())
    }

    #[cfg(test)]
    pub fn create(self: &Arc<Self>, owner: &str, ip: IpAddr, new: NewJob) -> View {
        let view = self.create_in_batch(owner, ip, new);
        self.persist();
        view
    }

    // The HTTP handler persists once per admitted batch, before returning its receipt.
    pub(crate) fn create_in_batch(self: &Arc<Self>, owner: &str, ip: IpAddr, new: NewJob) -> View {
        let NewJob {
            export,
            url,
            quality,
            route,
            provider,
            proxy,
            title,
        } = new;
        let title = title
            .map(|t| zm_engine::integration::clean(&t, TITLE_CHARS))
            .filter(|t| !t.is_empty());
        let (ctl, _) = watch::channel(Control::Play);
        let id;
        let view = {
            let mut g = self.lock();
            id = g.next;
            g.next += 1;
            let name = url
                .path()
                .rsplit('/')
                .next()
                .filter(|s| !s.is_empty())
                .unwrap_or("Media");
            let entry = Entry {
                export,
                job: Job {
                    id,
                    title: title
                        .clone()
                        .unwrap_or_else(|| name.chars().take(80).collect()),
                    quality,
                    route,
                    source: zm_core::source::platform(&url)
                        .or_else(|| url.host_str())
                        .unwrap_or_default()
                        .into(),
                    url,
                    state: State::Queued,
                    bytes: 0,
                    total: None,
                    speed: 0,
                },
                owner: owner.into(),
                ip,
                provider,
                proxy,
                ctl,
                file: None,
                thumb: None,
                created: now(),
                finished: None,
                run: 0,
                priority: false,
                seq: 0,
                pseq: 0,
                wake: None,
                holding: false,
                titled: title.is_some(),
                resolving: false,
            };
            g.jobs.insert(id, entry);
            let wait = Self::enqueue(&mut g, id);
            self.dispatch(&mut g);
            let view = g.jobs.get(&id).map(|e| self.view(&g, e));
            (view, wait)
        };
        let (view, wait) = view;
        if let Some(w) = wait {
            self.spawn(id, w);
        }
        view.expect("job was just inserted")
    }

    /// Puts a job (new or retried) at the back of the queue and returns what its worker needs.
    fn enqueue(g: &mut Inner, id: usize) -> Option<Waiting> {
        g.seq += 1;
        let seq = g.seq;
        let e = g.jobs.get_mut(&id)?;
        e.run += 1;
        e.job.state = State::Queued;
        e.job.bytes = 0;
        e.job.total = None;
        e.job.speed = 0;
        e.file = None;
        e.finished = None;
        e.priority = false;
        e.holding = false;
        e.seq = seq;
        let (ctl, ctl_rx) = watch::channel(Control::Play);
        e.ctl = ctl;
        let (tx, wake_rx) = oneshot::channel();
        e.wake = Some(tx);
        Some(Waiting {
            run: e.run,
            ctl_rx,
            wake_rx,
        })
    }

    /// Hands free transfer slots to the best waiting jobs: prioritized ones first, then first
    /// come first served; a visitor who already runs fewer transfers goes before one who runs more,
    /// so a long queue from one IP cannot starve the others.
    fn dispatch(&self, g: &mut Inner) {
        let max = self.cfg.max_running.max(1);
        while g.running < max {
            let mut busy: HashMap<&str, usize> = HashMap::new();
            for e in g.jobs.values().filter(|e| e.holding) {
                *busy.entry(e.owner.as_str()).or_default() += 1;
            }
            let Some(id) = g
                .jobs
                .values()
                .filter(|e| e.wake.is_some())
                .min_by_key(|e| {
                    let (class, order) = e.rank();
                    (
                        class,
                        busy.get(e.owner.as_str()).copied().unwrap_or(0),
                        order,
                    )
                })
                .map(|e| e.job.id)
            else {
                return;
            };
            let Some(e) = g.jobs.get_mut(&id) else { return };
            let Some(tx) = e.wake.take() else { return };
            e.holding = true;
            e.job.state = State::Running;
            g.running += 1;
            if tx.send(()).is_err() {
                // The worker is gone (job removed or cancelled): take the slot back.
                g.running -= 1;
                if let Some(e) = g.jobs.get_mut(&id) {
                    e.holding = false;
                }
            }
        }
    }

    /// (Re)start a job on a background task; it waits in the queue for a slot first.
    fn start(self: &Arc<Self>, id: usize) {
        let wait = {
            let mut g = self.lock();
            let wait = Self::enqueue(&mut g, id);
            self.dispatch(&mut g);
            wait
        };
        if let Some(w) = wait {
            self.spawn(id, w);
        }
    }

    fn spawn(self: &Arc<Self>, id: usize, w: Waiting) {
        let me = self.clone();
        self.resolve_title(id);
        tokio::spawn(async move {
            me.clone().work(id, w).await;
            me.persist();
        });
    }

    /// Looks the real title up in the background (oEmbed / platform API / page head) while the job
    /// waits or transfers, so the list shows a name instead of a bare id as soon as it is known.
    fn resolve_title(self: &Arc<Self>, id: usize) {
        let (url, proxy) = {
            let mut g = self.lock();
            let Some(e) = g.jobs.get_mut(&id).filter(|e| !e.titled && !e.resolving) else {
                return;
            };
            e.resolving = true;
            (e.job.url.clone(), e.proxy.clone())
        };
        let me = self.clone();
        tokio::spawn(async move {
            // Large imports should not trigger thousands of simultaneous metadata requests.
            static TITLES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(6);
            let Ok(_permit) = TITLES.acquire().await else {
                return;
            };
            if !me
                .lock()
                .jobs
                .get(&id)
                .is_some_and(|e| !e.titled && e.job.state != State::Cancelled)
            {
                if let Some(e) = me.lock().jobs.get_mut(&id) {
                    e.resolving = false;
                }
                return;
            }
            let found = net::with_proxy(proxy, zm_engine::title::lookup(&url)).await;
            {
                let mut g = me.lock();
                if let Some(e) = g.jobs.get_mut(&id) {
                    e.resolving = false;
                    if let Some(meta) = found
                        && !e.titled
                    {
                        e.job.title = meta.title;
                        e.titled = true;
                        if e.thumb.is_none() {
                            e.thumb = meta.thumbnail;
                        }
                    }
                }
            }
            me.persist();
        });
    }

    /// Jobs restored from `library.json` (or made by an older version) that never got a real
    /// title look for one when their owner opens the list. Needs a running Tokio runtime.
    pub fn backfill_titles(self: &Arc<Self>, owner: &str) {
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let ids: Vec<usize> = self
            .lock()
            .jobs
            .values()
            .filter(|e| {
                e.owner == owner
                    && !e.titled
                    && !e.resolving
                    && !open(e.job.state)
                    && e.job.state != State::Cancelled
            })
            .map(|e| e.job.id)
            .collect();
        for id in ids {
            self.resolve_title(id);
        }
    }

    /// Moves a queued job ahead of the normal queue (or back with `on == false`).
    /// Only jobs that still wait for a slot qualify.
    pub fn prioritize(&self, owner: &str, id: usize, on: bool) -> bool {
        let mut g = self.lock();
        g.seq += 1;
        let seq = g.seq;
        let Some(e) = g.jobs.get_mut(&id).filter(|e| e.owner == owner) else {
            return false;
        };
        if e.wake.is_none() || e.job.state != State::Queued {
            return false;
        }
        if on && !e.priority {
            e.pseq = seq;
        }
        e.priority = on;
        true
    }

    fn update(&self, id: usize, run: u64, f: impl FnOnce(&mut Entry)) {
        let mut g = self.lock();
        if let Some(e) = g.jobs.get_mut(&id).filter(|e| e.run == run) {
            f(e)
        }
    }

    async fn work(self: Arc<Self>, id: usize, w: Waiting) {
        let Waiting {
            run,
            mut ctl_rx,
            mut wake_rx,
        } = w;
        // Wait in the queue until the scheduler grants a slot; stay cancellable meanwhile.
        let granted = tokio::select! {
            r = &mut wake_rx => r.is_ok(),
            _ = ctl_rx.wait_for(|c| *c == Control::Cancel) => {
                // A slot may have been granted at the very same moment: then it is ours to return.
                wake_rx.close();
                let granted = wake_rx.try_recv().is_ok();
                if !granted {
                    self.update(id, run, |e| e.wake = None);
                }
                granted
            }
        };
        if !granted {
            self.update(id, run, |e| {
                if open(e.job.state) {
                    e.job.state = State::Cancelled;
                    e.finished = Some(Instant::now());
                }
            });
            return;
        }
        let _slot = Slot {
            store: self.clone(),
            id,
            run,
        };
        let (job, provider, proxy, ctl, export) = {
            let mut g = self.lock();
            let Some(e) = g.jobs.get_mut(&id).filter(|e| e.run == run) else {
                return;
            };
            if *e.ctl.borrow() == Control::Cancel {
                e.job.state = State::Cancelled;
                e.finished = Some(Instant::now());
                return;
            }
            e.job.state = State::Running;
            (
                e.job.clone(),
                e.provider.clone(),
                e.proxy.clone(),
                e.ctl.clone(),
                e.export.clone(),
            )
        };
        // Local mode stages temp files in `.tmp/<id>-<run>` and publishes finished files flat
        // into `data_dir` (or `Collections/<source>/<channel>` for channel/playlist downloads).
        // Shared servers keep each job isolated under `<id>/<run>`.
        let dir = if self.cfg.local {
            self.cfg.data_dir.join(".tmp").join(format!("{id}-{run}"))
        } else {
            self.cfg.data_dir.join(id.to_string()).join(run.to_string())
        };
        if std::fs::create_dir_all(&dir).is_err() {
            self.update(id, run, |e| {
                e.job.state = State::Failed("IO");
                e.finished = Some(Instant::now());
            });
            return;
        }
        let (tx, meter) = watch::channel::<Meter>((0, None));
        let use_api = job.route == zm_core::source::Route::Auto || job.route.can_use_api(&job.url);
        let mut export_job = job.clone();
        let export_proxy = proxy.clone();
        let thumb_proxy = proxy.clone();
        let auth = self.auth_cookies();
        let transfer = auth::with_auth(
            auth,
            net::with_proxy(
                proxy,
                transfer::run_with_thumb(
                    job,
                    if use_api { provider } else { None },
                    None,
                    Some(dir.clone()),
                    tx,
                    ctl_rx,
                ),
            ),
        );
        tokio::pin!(transfer);
        let mut tick = tokio::time::interval(Duration::from_millis(400));
        let (mut last, mut at, mut speed) = (0u64, Instant::now(), 0f64);
        let mut over = false;
        let ((outcome, thumb), over) = loop {
            tokio::select! {
                out = &mut transfer => break (out, over),
                _ = tick.tick() => {
                    let (bytes, total) = *meter.borrow();
                    let dt = at.elapsed().as_secs_f64().max(0.001);
                    let inst = bytes.saturating_sub(last) as f64 / dt;
                    speed = if speed == 0.0 { inst } else { speed * 0.6 + inst * 0.4 };
                    (last, at) = (bytes, Instant::now());
                    if bytes > self.cfg.max_bytes || total.is_some_and(|t| t > self.cfg.max_bytes) {
                        over = true;
                        let _ = ctl.send(Control::Cancel);
                    }
                    self.update(id, run, |e| {
                        e.job.state = if *e.ctl.borrow() == Control::Pause { State::Paused } else { State::Running };
                        e.job.bytes = bytes;
                        e.job.total = total;
                        e.job.speed = if e.job.state == State::Running { speed as u64 } else { 0 };
                    });
                }
            }
        };
        let outcome = if self.cfg.local {
            let final_outcome = match outcome {
                Ok(staged) => {
                    let placed = if let Some(export) = export {
                        if let Some(e) = self.lock().jobs.get(&id) {
                            export_job.title.clone_from(&e.job.title);
                        }
                        let moved = export
                            .target(&self.cfg.data_dir, &staged, &export_job)
                            .and_then(|(folder, name)| place_file(&staged, &folder, Some(&name)));
                        match moved {
                            Ok(dest) => {
                                let work = export.write_sidecars(
                                    &dest,
                                    &export_job,
                                    thumb.as_ref().map(|u| u.as_str()),
                                );
                                if !matches!(
                                    tokio::time::timeout(
                                        Duration::from_secs(20),
                                        net::with_proxy(export_proxy, work),
                                    )
                                    .await,
                                    Ok(Ok(()))
                                ) {
                                    tracing::warn!(
                                        id,
                                        "collection export incomplete, keeping downloaded file"
                                    );
                                }
                                Ok(dest)
                            }
                            Err(_) => {
                                tracing::warn!(
                                    id,
                                    "collection folder unavailable, saving in downloads folder"
                                );
                                place_file(&staged, &self.cfg.data_dir, None)
                            }
                        }
                    } else {
                        place_file(&staged, &self.cfg.data_dir, None)
                    };
                    placed.map_err(|_| "IO")
                }
                Err(code) => Err(code),
            };
            let _ = std::fs::remove_dir_all(&dir);
            final_outcome
        } else {
            if outcome.is_err() {
                let _ = std::fs::remove_dir_all(&dir);
            }
            outcome
        };
        let size = outcome
            .as_ref()
            .ok()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len());
        let cancelled = matches!(outcome, Err("CANCEL"));
        let mut cached_thumb: Option<String> = None;
        self.update(id, run, |e| {
            e.finished = Some(Instant::now());
            e.job.speed = 0;
            match &outcome {
                Ok(path) => {
                    e.job.state = State::Done;
                    e.job.bytes = size.unwrap_or(e.job.bytes);
                    e.job.total = size.or(e.job.total);
                    e.file = Some(path.clone());
                    e.thumb = thumb.map(|u| u.to_string()).or_else(|| e.thumb.take());
                    cached_thumb.clone_from(&e.thumb);
                    e.settle_title(path.file_stem().and_then(|s| s.to_str()));
                    e.provider = None;
                    e.proxy = None; // credentials do not outlive the transfer
                }
                Err(_) if over => e.job.state = State::Failed("LIMIT"),
                Err(_) if cancelled => e.job.state = State::Cancelled,
                Err(code) => e.job.state = State::Failed(refine(code, &e.job.source)),
            }
        });
        if self.cfg.local
            && let Some(url) = cached_thumb
        {
            cache_thumb(self.cfg.data_dir.clone(), id, url, thumb_proxy);
        }
    }

    /// Pause / resume / cancel. Returns false when the job is unknown or the
    /// action does not apply to its current state.
    pub fn control(&self, owner: &str, id: usize, c: Control) -> bool {
        let mut g = self.lock();
        let Some(e) = g.jobs.get_mut(&id).filter(|e| e.owner == owner) else {
            return false;
        };
        let ok = match (c, e.job.state) {
            (Control::Cancel, s) => open(s),
            (Control::Pause, State::Running) => true,
            (Control::Play, State::Paused) => true,
            _ => false,
        };
        if ok {
            match c {
                Control::Pause => e.job.state = State::Paused,
                Control::Play => e.job.state = State::Running,
                Control::Cancel => {
                    // Still waiting for a slot: leave the queue right away.
                    if e.wake.take().is_some() {
                        e.job.state = State::Cancelled;
                        e.finished = Some(Instant::now());
                    }
                }
            }
            let _ = e.ctl.send(c);
        }
        ok
    }
    pub fn retry(self: &Arc<Self>, owner: &str, id: usize) -> bool {
        {
            let g = self.lock();
            let Some(e) = g.jobs.get(&id).filter(|e| e.owner == owner) else {
                return false;
            };
            if !matches!(e.job.state, State::Failed(_) | State::Cancelled) {
                return false;
            }
        }
        self.start(id);
        true
    }
    /// Cancel, forget and delete the file of a job.
    pub fn remove(&self, owner: &str, id: usize) -> bool {
        let removed = {
            let mut g = self.lock();
            if !g.jobs.get(&id).is_some_and(|e| e.owner == owner) {
                return false;
            }
            g.jobs.remove(&id)
        };
        if let Some(e) = removed {
            let _ = e.ctl.send(Control::Cancel);
            cleanup_files(
                &self.cfg.data_dir,
                id,
                e.file.as_deref(),
                e.export.is_some(),
            );
        }
        self.persist();
        true
    }

    /// Drop finished jobs past the optional TTL, and stale limiter entries.
    pub fn sweep(&self) {
        let mut gone = vec![];
        {
            let mut g = self.lock();
            let ttl = self.cfg.ttl;
            g.jobs.retain(|id, e| {
                let keep = ttl.is_none_or(|ttl| e.finished.is_none_or(|f| f.elapsed() < ttl));
                if !keep {
                    gone.push((*id, e.file.clone(), e.export.is_some()));
                }
                keep
            });
            g.hits.retain(|_, q| {
                q.back()
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(3600))
            });
            g.discover.retain(|_, q| {
                q.back()
                    .is_some_and(|t| t.elapsed() < Duration::from_secs(60))
            });
        }
        for (id, file, keep_export) in &gone {
            cleanup_files(&self.cfg.data_dir, *id, file.as_deref(), *keep_export);
        }
        if !gone.is_empty() {
            self.persist();
        }
    }
}

/// Sites that answer an anonymous request with 401/403 because of a login wall or bot check.
const LOGIN_WALLS: [&str; 17] = [
    "Facebook",
    "Instagram",
    "Threads",
    "X",
    "Pinterest",
    "Reddit",
    "Telegram",
    "Douyin",
    "Kuaishou",
    "Xiaohongshu",
    "Weibo",
    "Xigua Video",
    "Mango TV",
    "Youku",
    "iQIYI",
    "Tencent Video",
    "Hongguo",
];

/// A bare `401` / `403` says little. On a site known for login walls it means "sign in needed"
/// (`ACCESS`); anywhere else the host refused this network or an expired link (`BLOCKED`).
fn refine(code: &'static str, source: &str) -> &'static str {
    match code {
        "401" | "403" if LOGIN_WALLS.contains(&source) => "ACCESS",
        "401" | "403" => "BLOCKED",
        other => other,
    }
}

/// `ZM-<title>-<tag>-<hash>` -> `<title>`; `<tag>` is `1080p`, `audio`, `m3u8`, `mp4`, `hd`...
fn clean_title(stem: &str) -> String {
    let s = stem.trim_start_matches("ZM-");
    let mut parts = s.rsplitn(3, '-');
    let (hash, tag, rest) = (parts.next(), parts.next(), parts.next());
    let tagged = hash.is_some_and(|h| h.len() >= 8 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        && tag.is_some_and(|q| {
            !q.is_empty()
                && q.chars().count() <= 18
                && q.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.'))
        })
        && rest.is_some_and(|r| !r.is_empty());
    let t = if tagged { rest.unwrap_or(s) } else { s };
    t.chars().take(TITLE_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(url: url::Url) -> NewJob {
        NewJob {
            export: None,
            url,
            quality: "Auto",
            route: Route::Direct,
            provider: None,
            proxy: None,
            title: None,
        }
    }

    fn store(queue: usize, hourly: usize) -> Arc<Store> {
        let mut cfg = Config::from_env();
        cfg.data_dir =
            std::env::temp_dir().join(format!("zm-test-{}-{queue}-{hourly}", std::process::id()));
        cfg.per_ip_queue = queue;
        cfg.per_ip_hourly = hourly;
        Store::new(cfg)
    }

    /// A waiting job registered without a worker, so the scheduler can be driven by hand.
    fn waiting(s: &Arc<Store>, owner: &str, ip: IpAddr, n: usize) -> (usize, Waiting) {
        let mut g = s.lock();
        let id = g.next;
        g.next += 1;
        let url = url::Url::parse(&format!("https://example.invalid/{n}.mp4")).unwrap();
        g.jobs.insert(
            id,
            Entry {
                export: None,
                job: Job {
                    id,
                    title: n.to_string(),
                    quality: "Auto",
                    route: Route::Direct,
                    source: "t".into(),
                    url,
                    state: State::Queued,
                    bytes: 0,
                    total: None,
                    speed: 0,
                },
                owner: owner.into(),
                ip,
                provider: None,
                proxy: None,
                ctl: watch::channel(Control::Play).0,
                file: None,
                thumb: None,
                created: now(),
                finished: None,
                run: 0,
                priority: false,
                seq: 0,
                pseq: 0,
                wake: None,
                holding: false,
                titled: true,
                resolving: false,
            },
        );
        let w = Store::enqueue(&mut g, id).unwrap();
        (id, w)
    }

    fn granted(w: &mut Waiting) -> bool {
        w.wake_rx.try_recv().is_ok()
    }

    /// Returns a granted slot, like a finished worker does.
    fn release(s: &Arc<Store>, id: usize, run: u64) {
        drop(Slot {
            store: s.clone(),
            id,
            run,
        });
    }

    fn scheduler(max_running: usize) -> Arc<Store> {
        let mut cfg = Config::from_env();
        cfg.data_dir = scratch(&format!("sched-{max_running}"));
        cfg.max_running = max_running;
        Store::new(cfg)
    }

    #[test]
    fn queued_jobs_start_first_come_first_served_when_a_slot_frees() {
        let s = scheduler(1);
        let ip: IpAddr = "203.0.113.20".parse().unwrap();
        let (a, mut wa) = waiting(&s, "x", ip, 1);
        let (b, mut wb) = waiting(&s, "x", ip, 2);
        let (c, mut wc) = waiting(&s, "x", ip, 3);
        s.dispatch(&mut s.lock());
        assert!(granted(&mut wa) && !granted(&mut wb) && !granted(&mut wc));
        assert_eq!(s.get("x", a).unwrap().job.state, State::Running);
        assert_eq!(s.get("x", b).unwrap().queue_pos, Some(1));
        assert_eq!(s.get("x", c).unwrap().queue_pos, Some(2));
        release(&s, a, wa.run);
        assert!(granted(&mut wb) && !granted(&mut wc));
        assert_eq!(s.get("x", c).unwrap().queue_pos, Some(1));
        release(&s, b, wb.run);
        assert!(granted(&mut wc));
        assert_eq!(s.lock().running, 1);
        release(&s, c, wc.run);
        assert_eq!(s.lock().running, 0);
    }

    #[test]
    fn prioritized_jobs_jump_the_queue_and_can_be_undone() {
        let s = scheduler(1);
        let ip: IpAddr = "203.0.113.21".parse().unwrap();
        let (a, mut wa) = waiting(&s, "x", ip, 1);
        s.dispatch(&mut s.lock());
        assert!(granted(&mut wa));
        let (b, mut wb) = waiting(&s, "x", ip, 2);
        let (c, mut wc) = waiting(&s, "x", ip, 3);
        let (d, mut wd) = waiting(&s, "x", ip, 4);
        // only waiting jobs qualify; the running one and strangers are refused
        assert!(!s.prioritize("x", a, true));
        assert!(!s.prioritize("y", c, true));
        assert!(s.prioritize("x", d, true));
        assert!(s.prioritize("x", c, true));
        let (vd, vc, vb) = (
            s.get("x", d).unwrap(),
            s.get("x", c).unwrap(),
            s.get("x", b).unwrap(),
        );
        assert_eq!(
            (vd.queue_pos, vc.queue_pos, vb.queue_pos),
            (Some(1), Some(2), Some(3))
        );
        assert!(vd.priority && vc.priority && !vb.priority);
        // undo: c goes back behind b (creation order)
        assert!(s.prioritize("x", c, false));
        assert_eq!(s.get("x", c).unwrap().queue_pos, Some(3));
        assert_eq!(s.get("x", b).unwrap().queue_pos, Some(2));
        release(&s, a, wa.run);
        assert!(granted(&mut wd) && !granted(&mut wb) && !granted(&mut wc));
        release(&s, d, wd.run);
        assert!(granted(&mut wb) && !granted(&mut wc));
        release(&s, b, wb.run);
        assert!(granted(&mut wc));
        // a job that already runs can no longer be prioritized
        assert!(!s.prioritize("x", c, true));
    }

    #[test]
    fn cancelling_or_removing_a_waiting_job_leaves_the_queue_without_leaking_slots() {
        let s = scheduler(1);
        let ip: IpAddr = "203.0.113.22".parse().unwrap();
        let (a, mut wa) = waiting(&s, "x", ip, 1);
        let (b, mut wb) = waiting(&s, "x", ip, 2);
        let (c, mut wc) = waiting(&s, "x", ip, 3);
        let (d, mut wd) = waiting(&s, "x", ip, 4);
        s.dispatch(&mut s.lock());
        assert!(granted(&mut wa));
        assert!(s.control("x", b, Control::Cancel));
        assert_eq!(s.get("x", b).unwrap().job.state, State::Cancelled);
        assert_eq!(s.get("x", b).unwrap().queue_pos, None);
        assert!(s.remove("x", c));
        assert_eq!(s.get("x", d).unwrap().queue_pos, Some(1));
        assert!(!s.prioritize("x", b, true));
        release(&s, a, wa.run);
        assert!(!granted(&mut wb) && !granted(&mut wc));
        assert!(granted(&mut wd));
        assert_eq!(s.lock().running, 1);
        release(&s, d, wd.run);
        assert_eq!(s.lock().running, 0);
        let _ = std::fs::remove_dir_all(&s.cfg.data_dir);
    }

    #[test]
    fn a_long_queue_from_one_visitor_does_not_starve_the_others() {
        let s = scheduler(2);
        let (ip_a, ip_b): (IpAddr, IpAddr) = (
            "203.0.113.23".parse().unwrap(),
            "203.0.113.24".parse().unwrap(),
        );
        let mut mine: Vec<_> = (0..4).map(|n| waiting(&s, "a", ip_a, n)).collect();
        let (other, mut wo) = waiting(&s, "b", ip_b, 9);
        s.dispatch(&mut s.lock());
        // `a` got the first slot; `b` is next although it queued later
        assert!(granted(&mut mine[0].1));
        assert!(granted(&mut wo));
        assert!(!granted(&mut mine[1].1));
        release(&s, other, wo.run);
        assert!(granted(&mut mine[1].1));
    }

    #[test]
    fn a_priority_job_of_one_visitor_beats_normal_jobs_of_all() {
        let s = scheduler(1);
        let ip: IpAddr = "203.0.113.25".parse().unwrap();
        let (a, mut wa) = waiting(&s, "a", ip, 1);
        s.dispatch(&mut s.lock());
        assert!(granted(&mut wa));
        let (_, mut wb) = waiting(&s, "b", ip, 2);
        let (c, mut wc) = waiting(&s, "a", ip, 3);
        assert!(s.prioritize("a", c, true));
        release(&s, a, wa.run);
        assert!(granted(&mut wc) && !granted(&mut wb));
    }

    #[test]
    fn bare_http_refusals_become_specific_codes() {
        assert_eq!(refine("403", "Pinterest"), "ACCESS");
        assert_eq!(refine("401", "Instagram"), "ACCESS");
        assert_eq!(refine("403", "Bilibili"), "BLOCKED");
        assert_eq!(refine("403", "cdn.example.org"), "BLOCKED");
        assert_eq!(refine("404", "Bilibili"), "404");
        assert_eq!(refine("PROTECTED", "Vimeo"), "PROTECTED");
    }

    #[test]
    fn titles_lose_the_quality_and_hash_suffix() {
        assert_eq!(
            clean_title("ZM-Me at the zoo-240p-4b0f48e4f4"),
            "Me at the zoo"
        );
        assert_eq!(clean_title("ZM-flower"), "flower");
        assert_eq!(clean_title("ZM-a-b-c"), "a-b-c");
        // any container / label tag goes, not just `<n>p` and `audio`
        assert_eq!(clean_title("ZM-Short film-m3u8-12c8f0dc39"), "Short film");
        assert_eq!(clean_title("ZM-TED talk-mp4-31dd2c8d70"), "TED talk");
        assert_eq!(clean_title("ZM-上海夜景-0p-31dd2c8d70"), "上海夜景");
    }

    #[tokio::test]
    async fn a_title_from_discover_is_kept_and_survives_a_restart() {
        let dir = scratch("titles");
        let cfg = |dir: &PathBuf| {
            let mut c = Config::from_env();
            c.data_dir = dir.clone();
            c
        };
        let first = Store::new(cfg(&dir));
        let ip: IpAddr = "203.0.113.30".parse().unwrap();
        let mut known = job(url::Url::parse("https://example.invalid/BV1uZU3YCEQC").unwrap());
        known.title = Some("  Con mèo\nđáng yêu  ".into());
        let with = first.create("me", ip, known);
        assert_eq!(with.job.title, "Con mèo đáng yêu");
        let bare = first.create(
            "me",
            ip,
            job(url::Url::parse("https://example.invalid/BV1other").unwrap()),
        );
        assert_eq!(bare.job.title, "BV1other", "placeholder until resolved");
        assert!(first.lock().jobs[&with.job.id].titled);
        assert!(!first.lock().jobs[&bare.job.id].titled);
        for id in [with.job.id, bare.job.id] {
            first.update(id, 1, |e| e.job.state = State::Failed("403"));
        }
        first.persist();
        drop(first);
        let second = Store::new(cfg(&dir));
        let (a, b) = (
            second.get("me", with.job.id).unwrap(),
            second.get("me", bare.job.id).unwrap(),
        );
        assert_eq!(a.job.title, "Con mèo đáng yêu");
        assert_eq!(b.job.title, "BV1other");
        assert!(second.lock().jobs[&a.job.id].titled);
        assert!(!second.lock().jobs[&b.job.id].titled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_finished_job_keeps_its_real_title_over_the_file_name() {
        let s = store(5, 5);
        let ip: IpAddr = "203.0.113.31".parse().unwrap();
        let mut named = job(url::Url::parse("https://example.invalid/clip.mp4").unwrap());
        named.title = Some("Real title: with / odd chars".into());
        let id = s.create("o", ip, named).job.id;
        let file = s.cfg.data_dir.join(format!("{id}.mp4"));
        std::fs::create_dir_all(&s.cfg.data_dir).unwrap();
        std::fs::write(&file, b"x").unwrap();
        // the worker's finishing step, as in `work`
        s.update(id, 1, |e| {
            e.job.state = State::Done;
            e.settle_title(Some("ZM-Real_title-720p-0123456789"));
            e.file = Some(file.clone());
        });
        assert_eq!(
            s.get("o", id).unwrap().job.title,
            "Real title: with / odd chars"
        );
        let plain = s
            .create(
                "o",
                ip,
                job(url::Url::parse("https://example.invalid/b.mp4").unwrap()),
            )
            .job
            .id;
        s.update(plain, 1, |e| {
            e.settle_title(Some("ZM-Fallback_name-720p-0123456789"))
        });
        assert_eq!(s.get("o", plain).unwrap().job.title, "Fallback_name");
        let _ = std::fs::remove_file(&file);
    }

    #[tokio::test]
    async fn new_jobs_wait_in_a_queue_and_only_the_extremes_are_refused() {
        let s = store(100, 4);
        let ip: IpAddr = "203.0.113.9".parse().unwrap();
        let u = |n: u8| url::Url::parse(&format!("https://example.com/{n}.mp4")).unwrap();
        assert_eq!(s.admit("a", ip, &u(1)), Ok(()));
        s.create("a", ip, job(u(1)));
        assert_eq!(s.admit("a", ip, &u(1)), Err("DUP"));
        // many unfinished jobs from one IP are accepted: they simply wait (no RATE_ACTIVE any more)
        for n in 2..=4 {
            assert_eq!(s.admit("a", ip, &u(n)), Ok(()));
            s.create("a", ip, job(u(n)));
        }
        // the hourly limit still applies
        assert_eq!(s.admit("b", ip, &u(5)), Err("RATE"));
        let other: IpAddr = "203.0.113.10".parse().unwrap();
        assert_eq!(s.admit("c", other, &u(5)), Ok(()));
    }

    #[test]
    fn the_queue_limit_counts_waiting_jobs_per_ip() {
        let s = store(2, 100);
        let ip: IpAddr = "203.0.113.26".parse().unwrap();
        let u = |n: u8| url::Url::parse(&format!("https://example.com/q{n}.mp4")).unwrap();
        let _w: Vec<_> = (0..2).map(|n| waiting(&s, "a", ip, n)).collect();
        assert_eq!(s.admit("a", ip, &u(1)), Err("QUEUE_FULL"));
        let other: IpAddr = "203.0.113.27".parse().unwrap();
        assert_eq!(s.admit("b", other, &u(1)), Ok(()));
    }

    #[tokio::test]
    async fn jobs_are_private_to_their_session() {
        let s = store(5, 5);
        let ip: IpAddr = "203.0.113.11".parse().unwrap();
        let v = s.create(
            "owner",
            ip,
            job(url::Url::parse("https://example.invalid/x.mp4").unwrap()),
        );
        assert!(s.get("owner", v.job.id).is_some());
        assert!(s.get("intruder", v.job.id).is_none());
        assert!(!s.control("intruder", v.job.id, Control::Cancel));
        assert!(!s.remove("intruder", v.job.id));
        assert!(s.remove("owner", v.job.id));
    }

    #[tokio::test]
    async fn finished_downloads_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("zm-test-restart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg = |dir: &PathBuf| {
            let mut c = Config::from_env();
            c.data_dir = dir.clone();
            c
        };
        let first = Store::new(cfg(&dir));
        let ip: IpAddr = "203.0.113.12".parse().unwrap();
        let v = first.create(
            "me",
            ip,
            job(url::Url::parse("https://example.invalid/clip.mp4").unwrap()),
        );
        // Pretend the worker finished: a file on disk and a Done entry.
        let folder = dir.join(v.job.id.to_string()).join("1");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("ZM-clip-1080p-abcdef0123.mp4");
        std::fs::write(&file, b"data").unwrap();
        first.update(v.job.id, 1, |e| {
            e.job.state = State::Done;
            e.job.bytes = 4;
            e.job.total = Some(4);
            e.file = Some(file.clone());
            e.finished = Some(Instant::now());
        });
        first.persist();
        drop(first);

        let second = Store::new(cfg(&dir));
        let back = second.get("me", v.job.id).expect("download is back");
        assert_eq!(back.job.state, State::Done);
        assert_eq!(back.file.as_deref(), Some(file.as_path()));
        assert!(second.get("someone else", v.job.id).is_none());
        // a new job never takes over the folder of a restored one
        let next = second.create(
            "me",
            ip,
            job(url::Url::parse("https://example.invalid/other.mp4").unwrap()),
        );
        assert!(next.job.id > v.job.id);
        assert!(second.remove("me", v.job.id));
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zm-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[tokio::test]
    async fn unfinished_jobs_come_back_interrupted_and_failures_are_kept() {
        let dir = scratch("interrupted");
        let cfg = |dir: &PathBuf| {
            let mut c = Config::from_env();
            c.data_dir = dir.clone();
            c
        };
        let first = Store::new(cfg(&dir));
        let ip: IpAddr = "203.0.113.13".parse().unwrap();
        let mk =
            |n: &str| job(url::Url::parse(&format!("https://example.invalid/{n}.mp4")).unwrap());
        let running = first.create("me", ip, mk("a")).job.id;
        let failed = first.create("me", ip, mk("b")).job.id;
        first.update(running, 1, |e| e.job.state = State::Running);
        first.update(failed, 1, |e| e.job.state = State::Failed("404"));
        // a half-written file of the running job must be cleaned up
        let part = dir.join(running.to_string()).join("1");
        std::fs::create_dir_all(&part).unwrap();
        std::fs::write(part.join("x.part"), b"half").unwrap();
        first.persist();
        drop(first);

        let second = Store::new(cfg(&dir));
        assert_eq!(
            second.get("me", running).unwrap().job.state,
            State::Failed("INTERRUPTED")
        );
        assert_eq!(
            second.get("me", failed).unwrap().job.state,
            State::Failed("404")
        );
        assert!(!part.exists());
        assert!(second.retry("me", running));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_app_adopts_files_from_before_the_library() {
        let dir = scratch("adopt");
        let folder = dir.join("7").join("1");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ZM-old clip-720p-0123456789.mp4"), b"12345").unwrap();
        std::fs::write(folder.join("note.txt"), b"x").unwrap();
        let mut c = Config::local(PathBuf::from("."), dir.clone());
        c.data_dir = dir.clone();
        let s = Store::new(c);
        let v = s.get("local", 7).expect("adopted");
        assert_eq!(
            (v.job.title.as_str(), v.job.state),
            ("old clip", State::Done)
        );
        assert_eq!(v.job.bytes, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_server_wide_quota_refuses_new_jobs() {
        let dir = scratch("quota");
        let mut c = Config::from_env();
        c.data_dir = dir.clone();
        c.max_total = Some(100);
        let s = Store::new(c);
        let ip: IpAddr = "203.0.113.14".parse().unwrap();
        let u = |n: u8| url::Url::parse(&format!("https://example.invalid/{n}.mp4")).unwrap();
        assert_eq!(s.admit("a", ip, &u(1)), Ok(()));
        let id = s.create("a", ip, job(u(1))).job.id;
        s.update(id, 1, |e| {
            e.job.state = State::Done;
            e.job.bytes = 150;
        });
        assert_eq!(s.admit("b", ip, &u(2)), Err("DISK"));
        assert!(s.remove("a", id));
        assert_eq!(s.admit("b", ip, &u(2)), Ok(()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn flat_local_files_dedupe_and_delete_safely() {
        let dir = scratch("flat-local");
        let stage = dir.join(".tmp").join("1-1");
        std::fs::create_dir_all(&stage).unwrap();
        let src1 = stage.join("ZM-clip-1080p-abcdef0123.mp4");
        let src2 = stage.join("ZM-clip-1080p-abcdef0123.mp4");
        std::fs::write(&src1, b"first").unwrap();
        let first = place_file(&src1, &dir, None).unwrap();
        assert_eq!(first, dir.join("ZM-clip-1080p-abcdef0123.mp4"));
        std::fs::write(&src2, b"second").unwrap();
        let second = place_file(&src2, &dir, None).unwrap();
        assert_eq!(second, dir.join("ZM-clip-1080p-abcdef0123 (2).mp4"));
        assert!(first.is_file() && second.is_file());
        // Leftover `.tmp` is cleaned on startup.
        let mut c = Config::local(PathBuf::from("."), dir.clone());
        c.data_dir = dir.clone();
        let _s = Store::new(c);
        assert!(!dir.join(".tmp").exists());
        // Deleting one flat file leaves the sibling untouched; keep_export preserves the file.
        cleanup_files(&dir, 1, Some(&first), false);
        assert!(!first.exists());
        assert!(second.is_file());
        cleanup_files(&dir, 2, Some(&second), true);
        assert!(second.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
