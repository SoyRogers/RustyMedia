use super::*;
use std::os::windows::ffi::OsStrExt;
#[link(name = "shlwapi")]
extern "system" {
    fn StrCmpLogicalW(a: *const u16, b: *const u16) -> i32;
}
fn list(current: &Path) -> (Vec<PathBuf>, usize) {
    let mut files = Vec::new();
    let category=kind(current);
    if let Some(dir) = current.parent().and_then(|p| std::fs::read_dir(p).ok()) {
        for e in dir.flatten() {
            let p = e.path();
            if kind(&p) != category || !e.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let key = e.file_name().encode_wide().chain([0]).collect::<Vec<u16>>();
            files.push((key, p));
        }
    }
    files.sort_unstable_by(|(a, _), (b, _)| {
        unsafe { StrCmpLogicalW(a.as_ptr(), b.as_ptr()) }
            .cmp(&0)
            .then_with(|| a.cmp(b))
    });
    let mut v: Vec<_> = files.into_iter().map(|(_, p)| p).collect();
    let i = v
        .iter()
        .position(|p| p == current)
        .or_else(|| {
            v.iter().position(|p| {
                p.to_string_lossy()
                    .eq_ignore_ascii_case(&current.to_string_lossy())
            })
        })
        .unwrap_or_else(|| {
            v.push(current.to_owned());
            v.len() - 1
        });
    (v, i)
}
pub(super) struct Folder {
    paths: Vec<PathBuf>,
    pos: usize,
    rx: Option<Receiver<(Vec<PathBuf>, usize)>>,
    queued: i32,
}
impl Folder {
    pub fn new(path: &Path, image: bool) -> Self {
        let mut folder = Self {
            paths: vec![],
            pos: 0,
            rx: None,
            queued: 0,
        };
        if image {
            let p = path.to_owned();
            let (tx, rx) = mpsc::channel();
            folder.rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(list(&p));
            });
        }
        folder
    }
    pub fn poll(&mut self) -> Option<i32> {
        let (v, pos) = self.rx.as_ref()?.try_recv().ok()?;
        self.rx = None;
        self.paths = v;
        self.pos = pos;
        Some(std::mem::take(&mut self.queued))
    }
    pub fn count(&self) -> usize {
        self.paths.len()
    }
    pub fn index(&self) -> usize {
        self.pos + 1
    }
    fn go(&mut self, dir: i32) -> Option<PathBuf> {
        if self.rx.is_some() {
            self.queued = self.queued.saturating_add(dir);
            return None;
        }
        let n = self.paths.len() as i64;
        if n < 2 {
            return None;
        }
        self.pos = (self.pos as i64 + dir as i64).rem_euclid(n) as usize;
        Some(self.paths[self.pos].clone())
    }
}
use std::{
    os::windows::fs::MetadataExt,
    time::{Duration, Instant},
};
pub(super) type Stamp = (u64, u64);
pub(super) fn stamp(path: &Path) -> Option<Stamp> {
    let m = path.metadata().ok()?;
    // Do not hydrate cloud placeholders, reparse points or offline files speculatively.
    if !m.is_file() || m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
        return None;
    }
    Some((m.last_write_time(), m.file_size()))
}
pub(super) fn local(path: &Path) -> bool {
    matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
}
struct Slot {
    path: PathBuf,
    stamp: Option<Stamp>,
    video: HWND,
    worker: Worker,
    generation: u64,
    status: Status,
    since: Instant,
}
impl Slot {
    fn poll(&mut self) {
        while let Ok(s) = self.worker.rx.try_recv() {
            if s.generation == self.generation {
                self.status = s;
                if self.status.ready {
                    let _ = self.worker.tx.send(Action::Standby(true));
                }
            }
        }
        if !self.status.ready
            && self.status.error.is_none()
            && self.since.elapsed() > Duration::from_secs(15)
        {
            self.status.error = Some("No se pudo decodificar este archivo.".into())
        }
    }
}
pub(super) struct Cache {
    free: Vec<HWND>,
    slots: Vec<Slot>,
    fill: bool,
    pending: Option<PathBuf>,
    deferred: bool,
    stamp: Option<Stamp>,
}
impl Cache {
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn new(free: Vec<HWND>, path: &Path) -> Self {
        Self {
            free,
            slots: vec![],
            fill: true,
            pending: None,
            deferred: false,
            stamp: if local(path) { stamp(path) } else { None },
        }
    }
    pub fn stop(&self) {
        for slot in &self.slots {
            let _ = slot.worker.tx.send(Action::Stop);
        }
    }
    fn ensure(&mut self, path: &Path, keep: Option<&Path>, explicit: bool) -> bool {
        let existing = self.slots.iter().position(|s| s.path == path);
        if existing.is_some() && !explicit {
            return true;
        }
        if !explicit && !local(path) {
            return false;
        }
        let version = if local(path) { stamp(path) } else { None };
        if !explicit && version.is_none() {
            return false;
        }
        if let Some(i) = existing {
            if self.slots[i].stamp == version {
                return true;
            }
        } else if let Some(video) = self.free.pop() {
            let worker = engine::start(path.to_owned(), video as isize, 0, true);
            self.slots.push(Slot {
                path: path.into(),
                stamp: version,
                video,
                worker,
                generation: 0,
                status: Default::default(),
                since: Instant::now(),
            });
            return true;
        }
        let Some(i) = existing.or_else(|| {
            self.slots
                .iter()
                .position(|s| Some(s.path.as_path()) != keep)
        }) else {
            return false;
        };
        let slot = &mut self.slots[i];
        slot.path = path.into();
        slot.stamp = version;
        slot.generation += 1;
        slot.status = Default::default();
        slot.since = Instant::now();
        slot.worker.load(path.into(), slot.generation);
        true
    }
}
impl Folder {
    pub(super) fn neighbor(&self, dir: i32) -> Option<&Path> {
        let n = self.paths.len() as i64;
        if n < 2 {
            return None;
        }
        Some(&self.paths[(self.pos as i64 + dir as i64).rem_euclid(n) as usize])
    }
}
impl Player {
    pub(super) fn refill(&mut self) {
        if !self.image
            || !self.cache.fill
            || self.gallery.count() < 2
            || self.cache.pending.is_some()
            || (!self.status.ready && self.status.error.is_none())
        {
            return;
        }
        self.cache.fill = false;
        let next = self.gallery.neighbor(1);
        let prev = self.gallery.neighbor(-1);
        if let Some(path) = next {
            self.cache.ensure(path, prev, false);
        }
        if prev != next {
            if let Some(path) = prev {
                self.cache.ensure(path, next, false);
            }
        }
    }
    pub(super) unsafe fn promote(&mut self, hwnd: HWND) -> Option<(HWND, Vec<u16>)> {
        for slot in &mut self.cache.slots {
            slot.poll();
        }
        if self.cache.deferred {
            if self.arrows.repeating {
                return None;
            }
            // Start just the final full-resolution decode when the key goes up.
            let target = self.cache.pending.clone()?;
            self.cache.deferred = false;
            self.cache.ensure(&target, None, true);
        }
        let path = self.cache.pending.as_deref()?;
        let slot = self.cache.slots.iter_mut().find(|s| s.path == path)?;
        if !slot.status.ready && slot.status.error.is_none() {
            return None;
        }
        if slot.status.ready {
            // The incoming mpv host is still hidden. Give Direct3D a frame to
            // resize its swap chain while the previous photo stays visible.
            let (w, h) = surface_extent(hwnd, slot.status.dims);
            if w > 0 && h > 0 && bounds(slot.video) != (w, h)
                && MoveWindow(slot.video, 0, 0, w, h, 0) != 0
            {
                return None;
            }
        }
        let old = self.video;
        std::mem::swap(&mut self.video, &mut slot.video);
        std::mem::swap(&mut self.path, &mut slot.path);
        std::mem::swap(&mut self.cache.stamp, &mut slot.stamp);
        std::mem::swap(&mut self.worker, &mut slot.worker);
        std::mem::swap(&mut self.generation, &mut slot.generation);
        std::mem::swap(&mut self.status, &mut slot.status);
        slot.since = Instant::now();
        let _ = slot.worker.tx.send(Action::Standby(true));
        slot.worker.overlay((String::new(), 1, 1));
        if self.zoom != 0. {
            slot.worker.zoom_to(0.)
        }
        if self.pan != (0., 0.) {
            slot.worker.move_to(0., 0.)
        }
        if self.angle != 0 {
            let _ = slot.worker.tx.send(Action::Rotate(0));
        }
        self.send(Action::Standby(false));
        self.cache.pending = None;
        self.cache.fill = true;
        if self.fallback != 0 {
            DeleteObject(self.fallback as HBITMAP);
            self.fallback = 0;
        }
        self.shown = false;
        self.remembered = false;
        self.zoom = 0.;
        self.angle = 0;
        self.pan = (0., 0.);
        self.anchor = None;
        self.drag = Hit::None;
        self.hover = Hit::None;
        self.last_osd = Default::default();
        self.buttons.clear();
        Some((
            old,
            wide(&format!(
                "{} — RustyMedia",
                self.path.file_name().unwrap_or_default().to_string_lossy()
            )),
        ))
    }
}
pub(super) unsafe fn step(hwnd: HWND, dir: i32) {
    let mut poll = false;
    let mut defer = false;
    with(|p| {
        if !p.image && !p.music {
            return;
        }
        let Some(next) = p.gallery.go(dir) else {
            return;
        };
        p.plan(dir.signum());
        if p.music {
            if p.arrows.repeating {
                // Held arrow: only show the track (cover/filename via the
                // preview pool). The audio load happens once, on release,
                // like the final full-resolution image in image browsing.
                p.music_pending = if next == p.path { None } else { Some(next) };
                defer = true;
                return;
            }
            p.music_pending = None;
            p.generation+=1;
            p.worker.load(next.clone(),p.generation);
            p.music_next=Some(next);
            return;
        }
        p.cache.deferred = false;
        if next == p.path {
            p.cache.pending = None;
            p.cache.fill = true;
            // Reverse direction before the pending image finished loading.
            poll = !p.shown;
            return;
        }
        let defer = p.arrows.repeating && p.quick.is_some()
            && (!p.cache.slots.is_empty() || !p.cache.free.is_empty());
        if defer || p.cache.ensure(&next, None, true) {
            p.cache.deferred = defer;
            p.cache.pending = Some(next);
            poll = true;
            // A second key repeat can replace a preview while mpv is hidden.
            if !p.shown && p.quick.is_some() {
                refresh(hwnd);
            }
        } else {
            // A machine unable to allocate a second surface can still use the current one.
            p.cache.pending = None;
            p.generation += 1;
            p.path = next;
            p.remembered = false;
            p.status = Status::default();
            p.zoom = 0.;
            p.pan = (0., 0.);
            p.angle = 0;
            p.worker.load(p.path.clone(), p.generation);
        }
    });
    if poll {
        update(hwnd);
    }
    if defer {
        repaint(hwnd);
    }
}
fn displayed((mut iw, mut ih): (i32, i32), w: i32, h: i32, angle: i32, zoom: f64) -> (f64, f64) {
    if angle % 180 != 0 {
        std::mem::swap(&mut iw, &mut ih)
    }
    if iw <= 0 || ih <= 0 {
        return (w.max(1) as f64, h.max(1) as f64);
    }
    let scale = (w as f64 / iw as f64).min(h as f64 / ih as f64) * zoom.exp2();
    ((iw as f64 * scale).max(1.), (ih as f64 * scale).max(1.))
}
impl Player {
    pub(super) fn drag_to(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let Some((u, v)) = self.anchor else { return };
        if (x, y) == (u, v) {
            return;
        }
        let (iw, ih) = displayed(self.status.dims, w, h, self.angle, self.zoom);
        self.pan.0 = (self.pan.0 + (x - u) as f64 / iw).clamp(-0.9, 0.9);
        self.pan.1 = (self.pan.1 + (y - v) as f64 / ih).clamp(-0.9, 0.9);
        self.anchor = Some((x, y));
        self.worker.move_to(self.pan.0, self.pan.1);
    }
}
#[test]
fn folder_order() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("test-images24");
    if !dir.is_dir() {
        return;
    }
    let (paths, pos) = list(&dir.join("Foto 2.jpg"));
    let mut folder = Folder {
        paths,
        pos,
        rx: None,
        queued: 0,
    };
    assert_eq!(folder.count(), 3);
    assert_eq!(folder.index(), 2);
    assert!(folder.go(1).unwrap().ends_with("Foto 10.webp"));
    assert!(folder.go(1).unwrap().ends_with("Foto 1.png"));
    assert!(folder.go(-1).unwrap().ends_with("Foto 10.webp"));
}
#[test]
fn letterbox_drag() {
    assert_eq!(displayed((800, 400), 500, 500, 0, 1.), (1000., 500.));
    assert_eq!(displayed((800, 400), 500, 500, 90, 1.), (500., 1000.));
}
