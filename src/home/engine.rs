use libloading::os::windows::{
    Library, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use std::{
    ffi::{c_char, c_void, CString},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};

type Handle = *mut c_void;
type Str = *const c_char;
#[repr(C)]
struct Event {
    id: i32,
    error: i32,
    userdata: u64,
    data: Handle,
}
struct Core {
    _lib: Library,
    ctx: Handle,
    opt: unsafe extern "C" fn(Handle, Str, Str) -> i32,
    set: unsafe extern "C" fn(Handle, Str, i32, Handle) -> i32,
    init: unsafe extern "C" fn(Handle) -> i32,
    cmd: unsafe extern "C" fn(Handle, *const Str) -> i32,
    get: unsafe extern "C" fn(Handle, Str, i32, Handle) -> i32,
    wait: unsafe extern "C" fn(Handle, f64) -> *const Event,
    destroy: unsafe extern "C" fn(Handle),
    free: unsafe extern "C" fn(Handle),
}
impl Drop for Core {
    fn drop(&mut self) {
        unsafe { (self.destroy)(self.ctx) }
    }
}
const IMAGE_GPU: [(&str, &str); 5] = [
    ("gpu-dumb-mode", "yes"),
    ("scale", "bilinear"),
    ("cscale", "bilinear"),
    ("dscale", "bilinear"),
    ("swapchain-depth", "1"),
];
// Local video only: shallower swapchain, bounded hwdec frame margin.
const VIDEO_GPU: [(&str, &str); 2] = [
    ("swapchain-depth", "2"),
    ("hwdec-extra-frames", "1"),
];
impl Core {
    unsafe fn new(dll: &Path) -> Result<Self, String> {
        let lib = Library::load_with_flags(
            dll,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
        .map_err(|_| "No se pudo cargar libmpv-2.dll desde la carpeta de RustyMedia.")?;
        macro_rules! sym {
            ($name:literal) => {
                *lib.get(concat!($name, "\0").as_bytes())
                    .map_err(|_| "La versión de libmpv es incompatible.")?
            };
        }
        let create: unsafe extern "C" fn() -> Handle = sym!("mpv_create");
        let opt = sym!("mpv_set_option_string");
        let set = sym!("mpv_set_property");
        let init = sym!("mpv_initialize");
        let cmd = sym!("mpv_command");
        let get = sym!("mpv_get_property");
        let wait = sym!("mpv_wait_event");
        let destroy = sym!("mpv_terminate_destroy");
        let free = sym!("mpv_free");
        let ctx = create();
        if ctx.is_null() {
            return Err("Error al iniciar el motor multimedia.".into());
        }
        Ok(Self {
            _lib: lib,
            ctx,
            opt,
            init,
            set,
            cmd,
            get,
            wait,
            destroy,
            free,
        })
    }
    fn option(&self, k: &str, v: &str) -> bool {
        let k = CString::new(k).unwrap();
        let v = CString::new(v).unwrap();
        unsafe { (self.opt)(self.ctx, k.as_ptr(), v.as_ptr()) >= 0 }
    }
    fn command(&self, args: &[&str]) -> bool {
        let Ok(data) = args
            .iter()
            .map(|x| CString::new(*x))
            .collect::<Result<Vec<_>, _>>()
        else {
            return false;
        };
        let ptrs: Vec<_> = data
            .iter()
            .map(|s| s.as_ptr())
            .chain([std::ptr::null()])
            .collect();
        unsafe { (self.cmd)(self.ctx, ptrs.as_ptr()) >= 0 }
    }
    fn number(&self, key: &'static [u8], mut v: f64) {
        unsafe {
            (self.set)(
                self.ctx,
                key.as_ptr().cast(),
                5,
                (&mut v as *mut f64).cast(),
            );
        }
    }
    fn num(&self, k: &'static [u8]) -> f64 {
        let mut x = 0.0f64;
        if unsafe { (self.get)(self.ctx, k.as_ptr().cast(), 5, (&mut x as *mut f64).cast()) } >= 0
            && x.is_finite()
        {
            x
        } else {
            0.
        }
    }
    fn flag(&self, k: &'static [u8]) -> bool {
        let mut x = 0i32;
        unsafe {
            (self.get)(self.ctx, k.as_ptr().cast(), 3, (&mut x as *mut i32).cast()) >= 0 && x != 0
        }
    }
    fn text(&self, k: &str) -> String {
        let Ok(name) = std::ffi::CString::new(k) else {
            return String::new();
        };
        let mut out: *const std::ffi::c_char = std::ptr::null();
        if unsafe {
            (self.get)(
                self.ctx,
                name.as_ptr(),
                1,
                (&mut out as *mut *const std::ffi::c_char).cast(),
            )
        } < 0
            || out.is_null()
        {
            return String::new();
        }
        let s = unsafe { std::ffi::CStr::from_ptr(out) }
            .to_string_lossy()
            .into_owned();
        unsafe { (self.free)(out as *mut std::ffi::c_void) };
        s
    }
    fn media_info(&self) -> Info {
        let tag = |key: &str| {
            let v = self.text(&format!("metadata/by-key/{key}"));
            let v = if v.is_empty() {
                self.text(&format!("metadata/{key}"))
            } else {
                v
            };
            v.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(320)
                .collect::<String>()
        };
        let artist = tag("artist");
        let date = tag("date");
        let codec = self.text("audio-codec-name");
        let rate = self.num(b"audio-params/samplerate\0") as i32;
        let channels = self.text("audio-params/hr-channels");
        let bitrate = (self.num(b"audio-bitrate\0") / 1000.).round() as i32;
        let mut tech = vec![];
        if !codec.is_empty() {
            tech.push(codec.to_uppercase());
        }
        if rate > 0 {
            tech.push(format!("{} Hz", rate));
        }
        if !channels.is_empty() {
            tech.push(channels);
        }
        if bitrate > 0 {
            tech.push(format!("{bitrate} kbps"));
        }
        Info {
            title: tag("title"),
            artist: if artist.is_empty() {
                tag("album_artist")
            } else {
                artist
            },
            album: tag("album"),
            date: if date.is_empty() { tag("year") } else { date },
            genre: tag("genre"),
            track: tag("track"),
            technical: tech.join("   ·   "),
            duration: self.num(b"duration\0"),
            dims: (self.num(b"dwidth\0") as i32, self.num(b"dheight\0") as i32),
            video: self.text("video-format").to_uppercase(),
            fps: self.num(b"container-fps\0"),
        }
    }
    fn start(
        &self,
        path: &Path,
        wid: isize,
        volume: i32,
        image: bool,
        probe: bool,
    ) -> Result<(), String> {
        for (k, v) in [
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("input-cursor", "no"),
            ("osc", "no"),
            ("terminal", "no"),
            ("keep-open", "yes"),
            ("idle", "yes"),
            ("volume-max", "100"),
            ("audio-display", "no"),
            ("audio-file-auto", "no"),
            ("sub-auto", "no"),
            ("autocreate-playlist", "no"),
            ("cursor-autohide", "no"),
            ("osd-level", "0"),
            ("network-timeout", "3"),
            ("demuxer-max-bytes", "32MiB"),
            ("demuxer-lavf-o", "protocol_whitelist=file"),
            ("access-references", "no"),
            ("load-unsafe-playlists", "no"),
            ("image-display-duration", "inf"),
            ("interpolation", "no"),
        ] {
            self.option(k, v);
        }
        if image {
            self.option("loop-file", "inf");
            self.option("audio", "no");
        }
        if probe {
            self.option("vo", "null");
            self.option("ao", "null");
            self.option("hwdec", "no");
        } else {
            if !self.option("wid", &wid.to_string()) {
                return Err("No se pudo conectar la superficie de vídeo.".into());
            }
            self.option("vo", "gpu,gpu-next");
            self.option("gpu-api", "d3d11");
            self.option("hwdec", "auto-safe");
            if !image && super::kind(path) == 1 {
                for (k, v) in VIDEO_GPU {
                    self.option(k, v);
                }
            }
            if image {
                // Keep the decoded texture at source resolution. Use the single-pass
                // GPU path instead of running full-size intermediate passes on each pan.
                for (k, v) in IMAGE_GPU {
                    self.option(k, v);
                }
            }
        }
        self.option("volume", &volume.clamp(0, 100).to_string());
        if unsafe { (self.init)(self.ctx) } < 0 {
            return Err("El motor de reproducción no pudo iniciarse.".into());
        }
        if !self.command(&[
            "loadfile",
            path.to_str().ok_or("La ruta no es Unicode.")?,
            "replace",
        ]) {
            return Err("No se pudo leer el archivo.".into());
        }
        Ok(())
    }
    fn events(&self, playing: &mut bool) -> Result<(), String> {
        loop {
            let e = unsafe { &*(self.wait)(self.ctx, 0.) };
            match e.id {
                0 => return Ok(()),
                1 => return Err("Se detuvo el motor multimedia.".into()),
                7 if !e.data.is_null() && unsafe { *e.data.cast::<i32>() } == 4 => {
                    return Err("No se pudo decodificar este archivo.".into())
                }
                21 => *playing = true,
                _ => {}
            }
        }
    }
    fn drain_track_events(&self, playing: &mut bool) {
        // A burst of loadfile replacements can leave multiple cancelled tracks.
        // Do not spin forever if the engine is shutting down.
        for _ in 0..32 {
            if self.events(playing).is_ok() {
                break;
            }
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub date: String,
    pub genre: String,
    pub track: String,
    pub technical: String,
    pub duration: f64,
    pub dims: (i32, i32),
    pub video: String,
    pub fps: f64,
}
impl Info {
    pub fn album_line(&self) -> String {
        [&self.album, &self.date, &self.genre]
            .into_iter()
            .filter(|v| !v.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("  ·  ")
    }
}
fn open_core() -> Result<Core, String> {
    #[cfg(test)]
    let dll = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/libmpv-2.dll");
    #[cfg(not(test))]
    let dll = std::env::current_exe()
        .map_err(|_| "Falta la carpeta de instalación.")?
        .with_file_name("libmpv-2.dll");
    unsafe { Core::new(&dll) }
}
pub fn inspect(path: &Path) -> Option<Info> {
    let core = open_core().ok()?;
    core.start(path, 0, 0, super::kind(path) == 3, true).ok()?;
    let t = std::time::Instant::now();
    let mut ready = false;
    while t.elapsed() < Duration::from_secs(4) {
        core.events(&mut ready).ok()?;
        if ready {
            return Some(core.media_info());
        }
        std::thread::sleep(Duration::from_millis(12));
    }
    None
}
#[derive(Clone, Debug, Default)]
pub struct Status {
    pub generation: u64,
    pub pos: f64,
    pub len: f64,
    pub paused: bool,
    pub ended: bool,
    pub video: bool,
    pub info: Option<std::sync::Arc<Info>>,
    pub dims: (i32, i32),
    pub ready: bool,
    pub error: Option<String>,
}
#[derive(Debug)]
pub enum Action {
    Play,
    Seek(f64),
    Skip(i32),
    Volume(i32),
    Mute(bool),
    Render(FrameSlot),
    Load(PathBuf, u64),
    Standby(bool),
    RefreshRate(u32),
    Rotate(i32),
    Loop(bool),
    Stop,
}
// One pending visual update per file. A high-rate wheel can replace an
// obsolete transform and its percentage label before the GPU consumes them.
#[derive(Default, Debug)]
pub struct Frame {
    zoom: Option<f64>,
    pan: Option<(f64, f64)>,
    overlay: Option<(String, i32, i32)>,
}
type FrameSlot = std::sync::Arc<std::sync::Mutex<Option<Frame>>>;
pub struct Worker {
    frame: FrameSlot,
    pub tx: Sender<Action>,
    pub rx: Receiver<Status>,
}
impl Worker {
    pub fn load(&mut self, path: PathBuf, generation: u64) {
        // Invalidate stale transforms but never consume the next image's first zoom.
        let _ = take_frame(&self.frame);
        self.frame = FrameSlot::default();
        let _ = self.tx.send(Action::Load(path, generation));
    }
    fn change(&self, edit: impl FnOnce(&mut Frame)) {
        let mut slot = self.frame.lock().unwrap_or_else(|p| p.into_inner());
        let wake = slot.is_none();
        edit(slot.get_or_insert_with(Frame::default));
        drop(slot);
        if wake {
            let _ = self.tx.send(Action::Render(self.frame.clone()));
        }
    }
    pub fn move_to(&self, x: f64, y: f64) {
        self.change(|f| f.pan = Some((x, y)))
    }
    pub fn zoom_to(&self, z: f64) {
        self.change(|f| f.zoom = Some(z))
    }
    pub fn overlay(&self, osd: (String, i32, i32)) {
        self.change(|f| f.overlay = Some(osd))
    }
}
fn take_frame(slot: &FrameSlot) -> Option<Frame> {
    slot.lock().unwrap_or_else(|p| p.into_inner()).take()
}
fn poll_delay(ready: bool, paused: bool, ended: bool, beat: Duration) -> Duration {
    if !ready {
        beat.clamp(Duration::from_millis(5), Duration::from_millis(8))
    } else if paused || ended {
        Duration::from_millis(260)
    } else {
        // The Timeline interpolates between samples at the monitor rate, so
        // playback only needs a fresh mpv snapshot every 30-33 ms.
        beat.clamp(Duration::from_millis(30), Duration::from_millis(33))
    }
}
impl Core {
    fn render(&self, slot: &FrameSlot, last_pan: &mut (f64, f64)) {
        let Some(frame) = take_frame(slot) else {
            return;
        };
        if let Some(z) = frame.zoom {
            self.number(b"video-zoom\0", z)
        }
        if let Some((x, y)) = frame.pan {
            if x != last_pan.0 {
                self.number(b"video-pan-x\0", x)
            }
            if y != last_pan.1 {
                self.number(b"video-pan-y\0", y)
            }
            *last_pan = (x, y);
        }
        if let Some((text, w, h)) = frame.overlay {
            self.command(&[
                "osd-overlay",
                "42",
                "ass-events",
                &text,
                &w.to_string(),
                &h.to_string(),
            ]);
        }
    }
}
fn image_loop(
    core: &Core,
    mut path: PathBuf,
    rx: &Receiver<Action>,
    output: &mpsc::SyncSender<Status>,
) {
    let mut generation = 0;
    let mut loading = true;
    let mut last_pan = (0., 0.);
    let mut ready = false;
    loop {
        if loading {
            let result = core.events(&mut ready);
            if ready || result.is_err() {
                let dims = (core.num(b"dwidth\0") as i32, core.num(b"dheight\0") as i32);
                let current = core.text("path");
                let matching = Path::new(&current) == path;
                if result.is_err() || (matching && dims.0 > 0 && dims.1 > 0) {
                    let ok = result.is_ok();
                    let status = Status {
                        generation,
                        ready: ok,
                        video: ok,
                        dims,
                        error: result.err(),
                        ..Default::default()
                    };
                    if output.send(status).is_err() {
                        return;
                    }
                    loading = false;
                } else {
                    ready = false;
                }
            }
        }
        let action = match rx.recv_timeout(Duration::from_millis(if loading { 8 } else { 500 })) {
            Ok(a) => a,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {
                if !loading {
                    let _ = core.events(&mut ready);
                }
                continue;
            }
        };
        match action {
            Action::Stop => break,
            Action::Render(slot) => core.render(&slot, &mut last_pan),
            Action::Rotate(d) => {
                core.command(&["set", "video-rotate", &d.to_string()]);
            }
            Action::Standby(on) => {
                core.command(&["set", "pause", if on { "yes" } else { "no" }]);
            }
            Action::Load(next, seq) => {
                core.command(&["set", "pause", "no"]);
                generation = seq;
                path = next;
                let _ = core.events(&mut ready);
                ready = false;
                loading = true;
                last_pan = (0., 0.);
                core.command(&["osd-overlay", "42", "none", ""]);
                core.number(b"video-zoom\0", 0.);
                core.number(b"video-pan-x\0", 0.);
                core.number(b"video-pan-y\0", 0.);
                core.command(&["set", "video-rotate", "0"]);
                if !path
                    .to_str()
                    .is_some_and(|p| core.command(&["loadfile", p, "replace"]))
                {
                    loading = false;
                    let _ = output.send(Status {
                        generation,
                        error: Some("El archivo no está disponible.".into()),
                        ..Default::default()
                    });
                }
            }
            _ => {}
        }
    }
}
pub fn start(path: PathBuf, wid: isize, vol: i32, image: bool) -> Worker {
    let (worker, surface) = start_deferred(path, image);
    let _ = surface.send((wid, vol));
    worker
}
pub fn start_deferred(path: PathBuf, image: bool) -> (Worker, Sender<(isize, i32)>) {
    let (tx, commands) = mpsc::channel();
    let (output, rx) = mpsc::sync_channel(3);
    let (surface_tx, surface_rx) = mpsc::channel();

    std::thread::spawn(move || {
        let result = (|| -> Result<(), String> {
            let core = open_core()?;
            let (wid, vol) = surface_rx
                .recv()
                .map_err(|_| "Se canceló la apertura del visor.".to_string())?;
            core.start(&path, wid, vol, image, cfg!(test))?;
            if image {
                image_loop(&core, path, &commands, &output);
                return Ok(());
            }
            let mut ready = false;
            let mut generation=0;
            let music=super::kind(&path)==2;
            let mut current = path;
            let mut started = Instant::now();
            let mut retry_tags = None;
            let mut info = None;
            let mut last_pan = (0., 0.);
            let mut cover = None;
            let mut beat = Duration::from_secs_f64(1.0 / 60.0);
            loop {
                if let Err(err)=core.events(&mut ready){
                    if !music{return Err(err)}
                    ready=false;
                    core.drain_track_events(&mut ready);
                    let p = core.text("path");
                    if !ready && (p.is_empty() || Path::new(&p) == current.as_path()) {
                        info=None;cover=None;
                        let _=output.send(Status{generation,error:Some(err),..Default::default()});
                    }
                }
                let video = core.num(b"width\0") > 0.;
                if ready && (info.is_none() || retry_tags.is_some_and(|at| Instant::now() >= at)) {
                    if music && Path::new(&core.text("path")) != current.as_path() {
                        ready = false;
                    } else if !music || core.num(b"audio-params/samplerate\0") > 0.
                        || started.elapsed() >= Duration::from_millis(850)
                    {
                        let tags = core.media_info();
                        // Some decoders deliver tags after audio starts. Recheck
                        // briefly, including while paused, but never blank a valid set.
                        let empty = tags.title.is_empty() && tags.artist.is_empty() && tags.album.is_empty();
                        retry_tags = (music && empty && started.elapsed() < Duration::from_secs(2))
                            .then(|| Instant::now() + Duration::from_millis(180));
                        if info.is_none() || !empty {
                            info = Some(std::sync::Arc::new(tags));
                        }
                    }
                }
                // A still picture is a video track in mpv. Only an attached picture in an
                // audio stream can be a cover, never a standalone image or a movie frame.
                if ready && video && cover.is_none() && (!music || info.is_some()) {
                    let audio = core.num(b"audio-params/samplerate\0") > 0.;
                    let is_cover = !image
                        && audio
                        && (0..core.num(b"track-list/count\0") as i32).any(|i| {
                            let key = |k: &str| core.text(&format!("track-list/{i}/{k}"));
                            key("type") == "video"
                                && key("selected") == "yes"
                                && key("albumart") == "yes"
                        });
                    cover = Some(is_cover);
                }
                let s = Status {
                    generation,
                    ready: ready && (!music || info.is_some()),
                    pos: core.num(b"time-pos\0"),
                    len: core.num(b"duration\0"),
                    paused: core.flag(b"pause\0"),
                    ended: core.flag(b"eof-reached\0"),
                    video: video && !cover.unwrap_or(false),
                    info: info.clone(),
                    dims: (core.num(b"dwidth\0") as i32, core.num(b"dheight\0") as i32),
                    error: None,
                };
                let ended = s.ended;
                let delay = poll_delay(s.ready, s.paused, s.ended, beat);
                if let Err(mpsc::TrySendError::Disconnected(_)) = output.try_send(s) {
                    return Ok(());
                }
                // Drain commands until the next poll is due. Render (pan/zoom/OSD)
                // is applied at once but neither repolls the properties nor
                // pushes the deadline back; discrete commands repoll at once.
                let deadline = Instant::now() + delay;
                'wait: loop {
                    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                        break 'wait;
                    };
                    match commands.recv_timeout(remaining) {
                        Err(mpsc::RecvTimeoutError::Timeout) => break 'wait,
                        Ok(Action::RefreshRate(hz)) => {
                            beat = Duration::from_secs_f64(1.0 / hz.clamp(1, 1000) as f64);
                        }
                        Ok(Action::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                        Ok(Action::Loop(on)) => {
                            core.command(&["set", "loop-file", if on { "inf" } else { "no" }]);
                            break 'wait;
                        }
                        Ok(Action::Render(slot)) => core.render(&slot, &mut last_pan),
                        Ok(Action::Play) => {
                            if ended {
                                core.command(&["seek", "0", "absolute+exact"]);
                                core.command(&["set", "pause", "no"]);
                            } else {
                                core.command(&["cycle", "pause"]);
                            }
                            break 'wait;
                        }
                        Ok(Action::Seek(t)) => {
                            core.command(&["seek", &t.max(0.).to_string(), "absolute+exact"]);
                            break 'wait;
                        }
                        Ok(Action::Skip(n)) => {
                            core.command(&["seek", &n.to_string(), "relative+exact"]);
                            break 'wait;
                        }
                        Ok(Action::Volume(v)) => {
                            core.command(&["set", "volume", &v.to_string()]);
                            break 'wait;
                        }
                        Ok(Action::Mute(v)) => {
                            core.command(&["set", "mute", if v { "yes" } else { "no" }]);
                            break 'wait;
                        }
                        Ok(Action::Rotate(d)) => {
                            core.command(&["set", "video-rotate", &d.to_string()]);
                            break 'wait;
                        }
                        Ok(Action::Load(next,seq)) if music=>{
                            generation=seq;
                            core.drain_track_events(&mut ready);
                            current=next;
                            started=Instant::now();
                            retry_tags=None;
                            info=None;ready=false;cover=None;
                            if !current.to_str().is_some_and(|f|core.command(&["loadfile",f,"replace"])){
                                let _=output.send(Status{generation,error:Some("El archivo no está disponible.".into()),..Default::default()});
                            }else if ended {core.command(&["set","pause","no"]);}
                            break 'wait;
                        }
                        Ok(Action::Load(..) | Action::Standby(_)) => {}
                    }
                }
            }
        })();
        if let Err(text) = result {
            let _ = output.send(Status {
                error: Some(text),
                ..Status::default()
            });
        }
    });
    (
        Worker {
            tx,
            rx,
            frame: Default::default(),
        },
        surface_tx,
    )
}

#[test]
fn samples() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dll = base.join("target/release/libmpv-2.dll");
    let root = base.join("../formats");
    if !root.is_dir() || !dll.is_file() {
        return;
    }
    let mut good = 0;
    let mut bad = vec![];
    for f in std::fs::read_dir(root).unwrap().flatten() {
        let p = f.path();
        let k = super::kind(&p);
        if k == 0 || !p.is_file() {
            continue;
        }
        let core = unsafe { Core::new(&dll).unwrap() };
        core.start(&p, 0, 0, k == 3, true).unwrap();
        let t = std::time::Instant::now();
        let mut ready = false;
        while t.elapsed() < Duration::from_secs(4) {
            if core.events(&mut ready).is_err() {
                break;
            }
            if ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let ok = ready
            && if k == 2 {
                core.num(b"audio-params/samplerate\0") > 0.
            } else {
                core.num(b"width\0") > 0.
            };
        if ok {
            if k == 3 {
                assert!(core.media_info().dims.0 > 0);
            }
            good += 1;
        } else {
            bad.push(f.file_name());
        }
    }
    let tagged = base.join("../samples/Silencio.wav");
    if tagged.exists() {
        let core = unsafe { Core::new(&dll).unwrap() };
        core.start(&tagged, 0, 0, false, true).unwrap();
        let mut ready = false;
        for _ in 0..250 {
            core.events(&mut ready).unwrap();
            if ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let info = core.media_info();
        println!("WAV {info:?}");
        assert_eq!(info.title, "Horizonte");
        assert_eq!(info.artist, "RustyMedia");
        assert_eq!(info.album, "Pruebas");
        assert!(info.technical.contains("Hz"));
    }
    println!("Decoded {good}, errors {bad:?}");
    assert!(bad.is_empty());
    assert!(good >= 28);
}

#[test]
fn rapid_music_metadata() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = base.parent().unwrap().join("tracks252");
    if !dir.join("6.flac").is_file() || !base.join("target/release/libmpv-2.dll").is_file() {
        return;
    }
    let song = |n| dir.join(format!("{n}.flac"));
    let mut worker = start(song(1), 0, 0, false);
    let mut generation = 0;
    for last in [1, 5, 2, 6, 3, 4] {
        if generation != 0 || last != 1 {
            for n in (1..=6).chain((1..=6).rev()).chain([last]) {
                generation += 1;
                worker.load(song(n), generation);
                std::thread::sleep(Duration::from_millis(7));
            }
        }
        let start = Instant::now();
        loop {
            assert!(start.elapsed() < Duration::from_secs(4), "track {last} timed out");
            let status = worker.rx.recv_timeout(Duration::from_secs(2)).unwrap();
            if status.generation != generation { continue; }
            assert_eq!(status.error, None);
            if !status.ready { continue; }
            let tags = status.info.unwrap();
            assert_eq!(tags.title, format!("Pista {last}"));
            assert_eq!(tags.artist, format!("Artista {last}"));
            assert_eq!(tags.album, format!("Album {last}"));
            break;
        }
    }
    worker.tx.send(Action::Stop).unwrap();
}
#[test]
fn coalesce_zoom_and_pan() {
    let (tx, rx) = mpsc::channel();
    let mut w = Worker {
        tx,
        rx: mpsc::channel().1,
        frame: Default::default(),
    };
    for i in 0..10000 {
        w.move_to(i as f64 / 10000., 0.25);
        w.zoom_to(i as f64 / 2000.);
        w.overlay((i.to_string(), 800, 600));
    }
    let Action::Render(slot) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert!(rx.try_recv().is_err());
    let frame = take_frame(&slot).unwrap();
    assert_eq!(frame.pan, Some((0.9999, 0.25)));
    assert_eq!(frame.zoom, Some(4.9995));
    assert_eq!(frame.overlay.unwrap().0, "9999");
    w.zoom_to(5.);
    w.load("next.png".into(), 1);
    w.zoom_to(1.);
    let Action::Render(old) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert!(take_frame(&old).is_none());
    assert!(matches!(rx.try_recv(), Ok(Action::Load(_, 1))));
    let Action::Render(next) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(take_frame(&next).unwrap().zoom, Some(1.));
}
#[test]
fn image_options_supported() {
    let dll = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/libmpv-2.dll");
    if !dll.is_file() {
        return;
    }
    let c = unsafe { Core::new(&dll).unwrap() };
    for (k, v) in IMAGE_GPU {
        assert!(c.option(k, v), "{k}");
    }
}
#[test]
fn video_options_supported() {
    let dll = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/release/libmpv-2.dll");
    if !dll.is_file() {
        return;
    }
    let c = unsafe { Core::new(&dll).unwrap() };
    for (k, v) in VIDEO_GPU {
        assert!(c.option(k, v), "{k}");
    }
}
#[test]
fn poll_delay_ranges() {
    let beat = Duration::from_secs_f64(1.0 / 60.0);
    assert_eq!(poll_delay(false, false, false, beat), Duration::from_millis(8));
    assert_eq!(
        poll_delay(false, false, false, Duration::from_millis(1)),
        Duration::from_millis(5)
    );
    assert_eq!(poll_delay(true, false, false, beat), Duration::from_millis(30));
    assert_eq!(
        poll_delay(true, false, false, Duration::from_millis(100)),
        Duration::from_millis(33)
    );
    assert_eq!(poll_delay(true, true, false, beat), Duration::from_millis(260));
    assert_eq!(poll_delay(true, false, true, beat), Duration::from_millis(260));
}
#[test]
fn switch_in_place() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"));
    let paths: Vec<_> = ["png.png", "jpg.jpg", "avif.avif", "gif.gif", "webp.webp"]
        .iter()
        .map(|name| base.parent().unwrap().join("formats").join(name))
        .collect();
    if !paths.iter().all(|p| p.is_file()) {
        return;
    }
    let dll = base.join("target/release/libmpv-2.dll");
    if !dll.is_file() {
        return;
    }
    let (tx, rx) = mpsc::channel();
    let (out, status) = mpsc::sync_channel(3);
    let f = paths[0].clone();
    let worker = std::thread::spawn(move || {
        let core = unsafe { Core::new(&dll).unwrap() };
        core.start(&f, 0, 0, true, true).unwrap();
        image_loop(&core, f, &rx, &out);
    });
    for (i, p) in paths.iter().enumerate() {
        if i != 0 {
            tx.send(Action::Load(p.clone(), i as u64)).unwrap();
        }
        let s = status.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(s.generation, i as u64);
        assert!(s.video && s.ready && s.dims.0 > 0, "{s:?}");
    }
    tx.send(Action::Stop).unwrap();
    worker.join().unwrap();
}
