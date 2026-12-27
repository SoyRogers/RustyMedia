use super::engine::{self, Action, Status, Worker};
use super::*;
use std::cell::Cell;
use std::time::{Duration, Instant};
#[path = "gallery.rs"]
mod gallery;
#[path = "overlay.rs"]
mod overlay;
#[path="preview.rs"] mod preview;
const BAR: i32 = 76;
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(period: u32) -> u32;
    fn timeEndPeriod(period: u32) -> u32;
}
// Sample the playback timeline at the display cadence. A 30 fps video can
// report the same timestamp on adjacent refreshes. Never change mpv's speed.
#[derive(Default)]
struct Timeline {
    anchor: Option<(Instant, f64)>,
    reported: Option<(Instant, f64, u64)>,
    position: f64,
}
impl Timeline {
    fn advance(&mut self, now: Instant, s: &Status) -> f64 {
        if !s.ready || s.paused || s.ended || s.len <= 0. || s.error.is_some() {
            self.anchor = None;
            self.reported = None;
            self.position = s.pos;
            return self.position;
        }
        let (last, stamp, generation) = self.reported.unwrap_or((now, s.pos, s.generation));
        let (at, base) = self.anchor.unwrap_or((now, s.pos));
        let mut predicted = base + now.duration_since(at).as_secs_f64();
        if generation != s.generation || (s.pos - predicted).abs() > 0.16 {
            predicted = s.pos;
        } else if s.pos != stamp {
            predicted += (s.pos - predicted).clamp(-0.025, 0.025) * 0.12;
        }
        if self.reported.is_none() || stamp != s.pos || generation != s.generation {
            self.reported = Some((now, s.pos, s.generation));
        } else if now.duration_since(last) > Duration::from_millis(100) {
            // Hold if decoding stalls instead of running past the media clock.
            predicted = self.position;
        }
        self.position = predicted.clamp(0., s.len);
        self.anchor = Some((now, self.position));
        self.position
    }
}

#[test]
fn playback_progress_between_video_frames() {
    for hz in [60, 75, 120, 144, 240] {
        let start = Instant::now();
        let mut timeline = Timeline::default();
        let mut sample = Status { ready: true, len: 12., ..Default::default() };
        let mut previous = -1.;
        for i in 0..hz {
            let elapsed = i as f64 / hz as f64;
            sample.pos = (elapsed * 30.).floor() / 30.;
            let t = timeline.advance(start + Duration::from_secs_f64(elapsed), &sample);
            assert!(t > previous && (t - elapsed).abs() < 0.04, "{hz} Hz, {t} s");
            previous = t;
        }
    }
}
#[test]
fn progress_handles_pause_seek_stall_and_new_track() {
    let now = Instant::now();
    let mut clock = Timeline::default();
    let mut s = Status { ready: true, pos: 4., len: 30., ..Default::default() };
    assert_eq!(clock.advance(now, &s), 4.);
    assert_eq!(clock.advance(now + Duration::from_millis(140), &s), 4.);
    s.pos = 20.;
    assert_eq!(clock.advance(now + Duration::from_millis(150), &s), 20.);
    s.paused = true;
    assert_eq!(clock.advance(now + Duration::from_secs(1), &s), 20.);
    s.paused = false;
    s.generation += 1;
    s.pos = 0.;
    assert_eq!(clock.advance(now + Duration::from_secs(2), &s), 0.);
}

// Use the viewer's frame clock, so Windows autorepeat never queues extra steps.
#[derive(Default)]
struct ArrowHold {
    active: Option<(i32, Instant)>,
    repeating: bool,
}
impl ArrowHold {
    fn press(&mut self, dir: i32, now: Instant) {
        self.active = Some((dir, now + Duration::from_millis(245)));
        self.repeating = false;
    }
    fn release(&mut self, dir: i32) -> bool {
        if self.active.is_some_and(|(d, _)| d == dir) {
            *self = Self::default();
            true
        } else {
            false
        }
    }
    fn tick(&mut self, now: Instant, visible: bool) -> Option<i32> {
        let (dir, due) = self.active?;
        if !visible || now < due {
            return None;
        }
        self.repeating = true;
        self.active = Some((dir, now + Duration::from_millis(105)));
        Some(dir)
    }
}
#[test]
fn held_arrows_wait_for_visible_frame_and_never_catch_up() {
    let start = Instant::now();
    let mut hold = ArrowHold::default();
    hold.press(1, start);
    assert_eq!(hold.tick(start + Duration::from_millis(180), true), None);
    let t = start + Duration::from_millis(250);
    assert_eq!(hold.tick(t, false), None);
    assert_eq!(hold.tick(t, true), Some(1));
    assert!(hold.repeating);
    let late = t + Duration::from_secs(1);
    assert_eq!(hold.tick(late, true), Some(1));
    assert_eq!(hold.tick(late, true), None);
    hold.release(1);
    assert!(!hold.repeating);
    assert_eq!(hold.tick(late + Duration::from_secs(1), true), None);
}
#[test]
fn tap_and_reverse_do_not_leave_a_held_arrow() {
    let start = Instant::now();
    let mut hold = ArrowHold::default();
    hold.press(-1, start);
    hold.release(-1);
    assert_eq!(hold.tick(start + Duration::from_secs(1), true), None);
    hold.press(1, start);
    hold.press(-1, start);
    hold.release(1);
    assert_eq!(hold.tick(start + Duration::from_millis(260), true), Some(-1));
    hold.release(-1);
    assert_eq!(hold.tick(start + Duration::from_secs(2), true), None);
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    None,
    Play,
    Skip(i32),
    Seek,
    Volume,
    Mute,
    Full,
    Zoom(i32),
    Fit,
    Rotate,
    Open,
    Reveal,
    Loop,
    Pin,
    Close,
    Min,
    More,
    Step(i32),
}
struct Player {
    clock: Sender<u32>,
    scheduled: bool,
    hz: u32,
    monitor: HMONITOR,
    timeline: Timeline,
    surface: Option<(i32, i32, canvas::Buffer)>,
    path: PathBuf,
    worker: Worker,
    video: HWND,
    status: Status,
    image: bool,
    arrows: ArrowHold,
    music:bool,
    music_next:Option<PathBuf>,
    // Track shown while an arrow is held, not yet actually loaded (see gallery::step).
    music_pending:Option<PathBuf>,
    previews:preview::Pool,
    preview_pending: Option<i32>,
    quick:Option<std::sync::Arc<preview::Picture>>, 
    gallery: gallery::Folder,
    generation: u64,
    cache: gallery::Cache,
    window_live: bool,
    volume: i32,
    mute: bool,
    zoom: f64,
    angle: i32,
    pan: (f64, f64),
    anchor: Option<(i32, i32)>,
    hover: Hit,
    drag: Hit,
    shown: bool,
    pinned: bool,
    repeat: bool,
    last_osd: (String, i32, i32),
    remembered: bool,
    fallback: isize,
    buttons: Vec<(Hit, RECT)>,
}
thread_local! {
    static PLAYER:RefCell<Option<Player>>=const{RefCell::new(None)};
    static SAVED:Cell<Option<(RECT,isize)>>=const{Cell::new(None)};
    static HIDE:Cell<bool>=const{Cell::new(false)};
}
fn vol_path() -> PathBuf {
    history().with_file_name("volume.txt")
}
fn volume() -> i32 {
    std::fs::read_to_string(vol_path())
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(52i32)
        .clamp(0, 100)
}
pub(super) fn time(t: f64) -> String {
    let t = t.max(0.) as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}
fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}
fn with(f: impl FnOnce(&mut Player)) {
    PLAYER.with(|p| {
        if let Ok(mut slot) = p.try_borrow_mut() {
            if let Some(p) = slot.as_mut() {
                f(p)
            }
        }
    })
}
unsafe fn logical(hwnd: HWND) -> (i32, i32) {
    let d = GetDpiForWindow(hwnd);
    let (w, h) = bounds(hwnd);
    (dip(w, d), dip(h, d))
}
unsafe fn reveal(hwnd: HWND) {
    SetTimer(hwnd, 2, 2100, None);
    if HIDE.replace(false) {
        repaint(hwnd);
    }
    request_frame(hwnd);
}
unsafe fn request_frame(hwnd: HWND) {
    if IsIconic(hwnd) != 0 { return; }
    with(|p| {
        if !p.scheduled {
            p.scheduled = p.clock.send(frame_interval(p.hz)).is_ok();
        }
    });
}
unsafe fn display_changed(hwnd: HWND, force: bool) {
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    with(|p| {
        if force || p.monitor != monitor {
            p.monitor = monitor;
            p.hz = monitor_hz(hwnd);
            if !p.image { p.send(Action::RefreshRate(p.hz)); }
        }
    });
}
unsafe fn sync_corners(hwnd: HWND) {
    // Maximized or fullscreen the frame covers whole edges: no rounded corners.
    corner_pref(hwnd, IsZoomed(hwnd) != 0 || SAVED.get().is_some());
}
unsafe fn repaint(hwnd: HWND) {
    if IsIconic(hwnd) != 0 {
        return;
    }
    let (w, h) = logical(hwnd);
    if w < 1 || h < 1 {
        return;
    }
    with(|p| {
        if p.shown {
            let osd = (overlay::draw(p, w, h, HIDE.get()), w, h);
            if p.last_osd != osd {
                p.worker.overlay(osd.clone());
                p.last_osd = osd;
            }
        } else {
            refresh(hwnd)
        }
    });
}
unsafe fn context(hwnd: HWND, lp: LPARAM) {
    let m = menu::Menu::new();
    let mut path = PathBuf::new();
    with(|p| {
        path = p.path.clone();
        if p.music && p.gallery.count()>1{
            m.add(20,"Pista anterior\t←");
            m.add(21,"Pista siguiente\t→");
            m.sep();
        }
        if p.image {
            if p.gallery.count() > 1 {
                m.add(20, "Imagen anterior\t←");
                m.add(21, "Imagen siguiente\t→");
                m.sep();
            }
            m.add(10, "Ajustar imagen\t0");
            m.add(11, "Acercar\t+");
            m.add(12, "Alejar\t−");
            m.add(13, "Girar 90°\tR");
        } else {
            m.add(
                14,
                if p.status.ended {
                    "Volver a reproducir\tEspacio"
                } else if p.status.paused {
                    "Reproducir\tEspacio"
                } else {
                    "Pausar\tEspacio"
                },
            );
            m.add(
                15,
                if p.mute {
                    "Activar sonido\tM"
                } else {
                    "Silenciar\tM"
                },
            );
            m.add(
                16,
                if p.repeat {
                    "Desactivar repetición"
                } else {
                    "Repetir archivo"
                },
            );
        }
        m.sep();
        m.add(
            17,
            if SAVED.get().is_some() {
                "Salir de pantalla completa\tF11"
            } else {
                "Pantalla completa\tF11"
            },
        );
        m.add(
            18,
            if p.pinned {
                "Dejar de fijar ventana"
            } else {
                "Siempre visible"
            },
        );
    });
    m.sep();
    m.add(19, "Abrir otro archivo…\tCtrl+O");
    m.files();
    let id = m.run(hwnd, menu::point(hwnd, lp));
    let a = match id {
        20 => Hit::Step(-1),
        21 => Hit::Step(1),
        10 => Hit::Fit,
        11 => Hit::Zoom(1),
        12 => Hit::Zoom(-1),
        13 => Hit::Rotate,
        14 => Hit::Play,
        15 => Hit::Mute,
        16 => Hit::Loop,
        17 => Hit::Full,
        18 => Hit::Pin,
        19 => Hit::Open,
        _ => {
            menu::file_action(hwnd, &path, id);
            return;
        }
    };
    do_action(hwnd, a);
}
unsafe fn do_action(hwnd: HWND, id: Hit) {
    match id {
        Hit::Step(dir) => {
            gallery::step(hwnd, dir);
            return;
        }
        Hit::Full => fullscreen(hwnd),
        Hit::More => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            context(hwnd, ((pt.y as u16 as isize) << 16) | pt.x as u16 as isize);
            return;
        }
        Hit::Close => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            return;
        }
        Hit::Min => {
            ShowWindow(hwnd, SW_MINIMIZE);
            return;
        }
        Hit::Pin => {
            let mut pin = false;
            with(|p| {
                p.pinned = !p.pinned;
                pin = p.pinned;
            });
            SetWindowPos(
                hwnd,
                if pin { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE,
            );
        }
        Hit::Reveal => {
            let mut path = PathBuf::new();
            with(|p| path = p.path.clone());
            menu::file_action(hwnd, &path, menu::REVEAL);
            return;
        }
        Hit::Open => {
            if let Some(p) = select(hwnd) {
                if let Err(e) = open_one(p, 0) {
                    MessageBoxW(
                        hwnd,
                        wide(tr(e)).as_ptr(),
                        wide("RustyMedia").as_ptr(),
                        MB_ICONERROR,
                    );
                }
            }
        }
        _ => with(|p| p.action(id)),
    }
    if matches!(id,Hit::Rotate|Hit::Fit){
        let mut dims=(0,0);
        with(|p|if p.shown{dims=p.frame_size()});
        native_size(hwnd,dims);
    }
    repaint(hwnd);
}
fn progress_rect(w: i32, h: i32, d: u32, old: f64, pos: f64, len: f64) -> Option<RECT> {
    let track = (dip(h, d) - 112).max(60);
    let width = (dip(w, d) - 40).max(1);
    // A changed second redraws the elapsed label; a jump/seek lands anywhere.
    if old as u64 != pos as u64 || pos < old || pos - old > 1. {
        return Some(RECT {
            left: 0,
            right: w,
            top: px(track - 10, d),
            bottom: px(track + 49, d),
        });
    }
    // Centres as drawn by track(): 20 DIP plus the truncated progress.
    let center = |v: f64| 20 + ((v.max(0.) / len.max(0.01)).clamp(0., 1.) * width as f64) as i32;
    let (a, b) = (center(old), center(pos));
    if a == b {
        return None;
    }
    // 7 DIP is the largest knob radius (14 DIP on hover); +1 guards rounding.
    let margin = 8;
    Some(RECT {
        left: px(a.min(b) - margin, d).max(0),
        right: px(a.max(b) + margin, d).min(w),
        top: px(track - 10, d),
        bottom: px(track + 10, d),
    })
}
#[test]
fn progress_rect_covers_knob_travel() {
    let r = progress_rect(680, 384, 96, 10., 10.2, 100.).unwrap();
    assert_eq!((r.left, r.right, r.top, r.bottom), (76, 93, 262, 282));
    let r = progress_rect(1360, 768, 192, 10., 10.2, 100.).unwrap();
    assert_eq!((r.left, r.right, r.top, r.bottom), (152, 186, 524, 564));
    assert!(progress_rect(680, 384, 96, 10., 10.05, 100.).is_none());
    for (old, pos) in [(10.9, 11.), (10.8, 10.2)] {
        let r = progress_rect(680, 384, 96, old, pos, 100.).unwrap();
        assert_eq!((r.left, r.right, r.top, r.bottom), (0, 680, 262, 321));
    }
}
unsafe fn update(hwnd: HWND) {
    let mut redraw = false;
    let mut progress = None;
    let mut show = null_mut();
    let mut dims = (0, 0);
    let mut first = false;
    let mut switched = None;
    let mut title=None;

    let mut queued = 0;
    let mut hide = null_mut();
    with(|p| {
        if let Some(n) = p.gallery.poll() {
            queued = n;p.plan(0);
            redraw = true;
        }
        let got = p.previews.poll();
        redraw |= got && p.music;
        if got && p.image && p.quick.is_none() {
            let target = p
                .gallery
                .neighbor(0)
                .map(|q| q.to_owned())
                .unwrap_or_else(|| p.path.clone());
            if let Some(q) = p.previews.get(&target) {
                p.quick = Some(q);
                redraw = true;
            }
        }
        switched = p.promote(hwnd);
        if switched.is_some(){p.quick=None;}
        // Promote a ready neighbour directly. The active worker still describes
        // the old photo while a different image is pending.
        if p.cache.pending() && p.quick.is_some() && p.shown {
            p.shown = false;
            hide = p.video;
        }
        redraw |= switched.is_some();
        while let Ok(mut s) = p.worker.rx.try_recv() {
            if s.generation != p.generation {
                continue;
            }
            if p.music{
                if !s.ready && s.error.is_none(){continue}
                // Music always uses the metadata panel, even if mpv reports a
                // transient video stream while replacing the embedded cover.
                s.video = false;
                redraw |= s.info != p.status.info;
                if let Some(next)=p.music_next.take(){
                    p.path=next;p.remembered=false;p.drag=Hit::None;
                    title=Some(wide(&format!("{} — RustyMedia",p.path.file_name().unwrap_or_default().to_string_lossy())));
                    redraw=true;
                }
            }
            if s.ended && s.len > 0. {
                s.pos = s.len;
            }
            redraw |= s.ready != p.status.ready
                || s.error != p.status.error
                || s.video != p.status.video
                || s.paused != p.status.paused
                || (!p.image
                    && (s.ended != p.status.ended
                        || s.len != p.status.len));
            if !p.image && p.shown && s.video && s.dims!=p.status.dims {dims=s.dims;}
            p.status = s;
        }
        if !p.image {
            let previous = p.timeline.position;
            let current = p.timeline.advance(Instant::now(), &p.status);
            if previous != current && p.drag != Hit::Seek && p.status.ready &&
                (p.music || !HIDE.get()) && p.music_pending.is_none() {
                progress = Some((p.music, previous, current, p.status.len));
            }
        }
        if p.status.error.is_some() && p.shown {
            hide = p.video;
            p.shown = false;
        }
        if p.fallback == 0
            && !p.remembered
            && p.status.error.is_some() && p.image
        {
            p.fallback = thumbnail(&p.path);
            if p.fallback!=0{dims=preview::bitmap_size(p.fallback);}
            if p.fallback == 0 && p.status.error.is_some() {
                p.remembered = true;
            }
        }
        if p.status.ready && p.status.video && !p.shown && !p.cache.pending() {
            p.shown = true;
            show = p.video;
            dims = p.status.dims;

            redraw = true;
        }
        if !p.window_live && (p.status.ready || p.status.error.is_some()) {
            first = true;
            p.window_live = true;
            if let Some(dir) = p.preview_pending.take() {
                p.plan(dir);
            }
        }
        if (p.status.ready || p.fallback != 0) && !p.remembered {
            p.remembered = true;
            remember(&p.path);
        }
    });
    if let Some(t)=title{SetWindowTextW(hwnd,t.as_ptr());}
    if !hide.is_null() {
        ShowWindow(hide, SW_HIDE);
        refresh(hwnd);
    }
    if let Some((_, name)) = &switched {
        SetWindowTextW(hwnd, name.as_ptr());
        HIDE.set(false);
    }
    // Show the new surface and hide the previous one before any resize to
    // the new aspect, so the old image is never repainted at the new size.
    if !show.is_null() {
        SetWindowPos(
            show,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        reveal(hwnd);
    }
    if let Some((previous, _)) = &switched {
        ShowWindow(*previous, SW_HIDE);
    }
    if dims.0>0 {native_size(hwnd,dims);}
    if switched.is_some() && show.is_null() {
        refresh(hwnd);
    }
    if redraw {
        repaint(hwnd);
    } else if let Some((music, old, pos, len)) = progress {
        if music {
            // Only repaint the seek strip or its elapsed time, never the
            // artwork and metadata, for an ordinary playback tick.
            let d = GetDpiForWindow(hwnd);
            let (w,h) = bounds(hwnd);
            if let Some(r) = progress_rect(w,h,d,old,pos,len) {
                InvalidateRect(hwnd, &r, 0);
            }
        } else {
            repaint(hwnd);
        }
    }
    if first {
        KillTimer(hwnd, 7);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
    }
    if queued != 0 {
        gallery::step(hwnd, queued);
    }
    if IsIconic(hwnd) == 0 {
        with(|p| p.refill());
    }
}
unsafe fn paint_window(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let (w, h) = bounds(hwnd);
    if w > 0 && h > 0 && IsIconic(hwnd) == 0 {
        with(|p| {
            if p.shown {
                // Exposed parent area around the mpv child (e.g. while the
                // window takes the size of an image with another aspect):
                // paint it black instead of leaving it unpainted.
                FillRect(dc, &ps.rcPaint, GetStockObject(BLACK_BRUSH));
                return;
            }
            let reuse = p.surface.as_ref().is_some_and(|(a,b,_)| (*a,*b) == (w,h));
            if !reuse {
                p.surface = canvas::Buffer::new(w,h).map(|buf| (w,h,buf));
            }
            let Some((_,_,buf)) = &p.surface else {return};
            let mem = buf.dc;
            let d = GetDpiForWindow(hwnd);
            let (lw, lh) = (dip(w,d), dip(h,d));
            let c = Canvas(mem,d);
            let track = (lh - 112).max(60);
            let r = ps.rcPaint;
            if reuse && p.music && p.status.ready && p.status.error.is_none()
                && r.top >= c.p(track-10) && r.bottom <= c.p(track+49) {
                let saved = SaveDC(mem);
                IntersectClipRect(mem,r.left,r.top,r.right,r.bottom);
                c.fill(rect(0,track-10,lw+2,59),0x212225,0);
                let count = p.buttons.len();
                p.paint_seek(&c,lw,lh,track);
                p.buttons.truncate(count);
                RestoreDC(mem,saved);
            } else {
                p.paint(&c, lw, lh);
            }
            BitBlt(dc,r.left,r.top,r.right-r.left,r.bottom-r.top,mem,r.left,r.top,SRCCOPY);
        });
    }
    EndPaint(hwnd, &ps);
}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let dpi = GetDpiForWindow(hwnd);
    let (x, y) = (
        dip(lp as i16 as i32, dpi),
        dip((lp >> 16) as i16 as i32, dpi),
    );
    match msg {
        WM_CREATE => {
            let border = 0xfffffffeu32;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR as u32,
                (&border as *const u32).cast(),
                4,
            );
            DragAcceptFiles(hwnd, 1);
        }
        WM_SIZING => {
            let mut dims=(0,0);
            with(|p|{if p.shown {dims=p.frame_size();}});
            if dims.0>0 && dims.1>0 {
                constrain(&mut *(lp as *mut RECT),wp as u32,dims);
                return 1;
            }
        }
        WM_GETMINMAXINFO => {
            let mut music=false;
            with(|p|music=p.music);
            if !music {
                (*(lp as *mut MINMAXINFO)).ptMinTrackSize=POINT{x:1,y:1};
                return 0;
            }
            (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x:px(360,dpi),y:px(220,dpi),
            };
        }
        WM_THEMECHANGED | WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            let mut image = false;
            with(|p| image = p.image);
            apply_window_theme(hwnd, !image);
            sync_corners(hwnd);
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => paint_window(hwnd),
        WM_DPICHANGED => resize_dpi(hwnd, lp),
        WM_CONTEXTMENU => context(hwnd, lp),
        WM_SYSKEYDOWN if wp as u16 == VK_RETURN => {
            let mut path = None;
            with(|p| path = Some(p.path.clone()));
            if let Some(p) = path {
                properties::show(hwnd, &p);
            }
        }
        WM_NCCALCSIZE if (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_POPUP) != 0 => return 0,
        WM_NCHITTEST if (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_POPUP) != 0 => {
            if SAVED.get().is_some() {
                return HTCLIENT as isize;
            }
            let mut pt = POINT {
                x: lp as i16 as i32,
                y: (lp >> 16) as i16 as i32,
            };
            ScreenToClient(hwnd, &mut pt);
            let (x, y) = (dip(pt.x, dpi), dip(pt.y, dpi));
            let (w, h) = logical(hwnd);
            let edge = match (x < 5, x >= w - 5, y < 5, y >= h - 5) {
                (true, _, true, _) => HTTOPLEFT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, _, _, _) => HTLEFT,
                (_, true, _, _) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ if y < 38 && x < w - if w<300 {72}else{207} => HTCAPTION,
                _ => HTCLIENT,
            };
            return edge as isize;
        }
        WM_NCMOUSEMOVE => {
            with(|p| p.hover = Hit::None);
            reveal(hwnd);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_NCLBUTTONDBLCLK if wp == HTCAPTION as usize => fullscreen(hwnd),
        WM_NCRBUTTONUP if wp == HTCAPTION as usize => context(hwnd, lp),
        WM_TIMER if wp == 2 => {
            let mut hide = false;
            with(|p| {
                hide = p.shown && p.drag == Hit::None && p.hover == Hit::None;
            });
            if hide {
                HIDE.set(true);
                KillTimer(hwnd, 2);
                repaint(hwnd);
            }
        }
        WM_TIMER if wp == 5 => {
            if lang::reload() {
                repaint(hwnd);
            }
        }
        WM_TIMER if wp == 7 => {
            KillTimer(hwnd, 7);
            with(|p| {
                if !p.window_live {
                    p.status.error = Some("No se pudo decodificar este archivo.".into());
                }
            });
            update(hwnd);
        }
        WM_DISPLAYCHANGE | WM_MOVE | WM_EXITSIZEMOVE => {
            display_changed(hwnd, msg != WM_MOVE);
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        grid::FRAME | WM_TIMER if msg == grid::FRAME || wp == 1 => {
            let mut step = None;
            let mut skip = false;
            with(|p| {
                if msg == grid::FRAME {
                    p.scheduled = false;
                } else if p.scheduled {
                    skip = true;
                    return;
                }
                // Held-arrow steps show a preview right away: for music that is
                // the pending track itself, so it never waits for a load.
                let visible = p.gallery.count() > 1
                    && (p.music
                        || !p.cache.pending()
                        || (!p.shown && p.quick.is_some()));
                step = p.arrows.tick(Instant::now(), visible);
            });
            if skip { return 0; }
            if let Some(dir) = step {
                reveal(hwnd);
                gallery::step(hwnd, dir);
            } else {
                update(hwnd);
            }
            let mut active = false;
            with(|p| {
                active = !p.window_live || p.arrows.active.is_some() || p.cache.pending()
                    || p.music_next.is_some() || (!p.image && p.status.ready && !p.status.paused
                        && !p.status.ended && (p.music || !HIDE.get()));
            });
            if active { request_frame(hwnd); }
        }
        WM_SIZE => {
            sync_corners(hwnd);
            if wp == 1 {
                // SIZE_MINIMIZED: no resize or repaint until restored.
                return 0;
            }
            size_video(hwnd);
            request_frame(hwnd);
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            // Do not leave the title bar and transport controls painted after
            // the pointer has actually left the player. The child video
            // surface can also emit this message, so verify the pointer is
            // outside the whole top-level window before hiding the OSD.
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let outside = WindowFromPoint(pt).is_null()
                || IsChild(hwnd, WindowFromPoint(pt)) == 0
                    && WindowFromPoint(pt) != hwnd;
            with(|p| p.hover = Hit::None);
            if outside {
                HIDE.set(true);
                KillTimer(hwnd, 2);
            }
            repaint(hwnd);
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut track);
            reveal(hwnd);
            let (w, h) = bounds(hwnd);
            let mut changed = false;
            let mut hand = false;
            with(|p| {
                let target = if p.anchor.is_some() {
                    Hit::None
                } else {
                    p.hit(x, y)
                };
                hand = target != Hit::None;
                changed = p.hover != target;
                p.hover = target;
                if p.drag != Hit::None {
                    p.slide(p.drag, x);
                    changed = true;
                }
                if p.anchor.is_some() {
                    p.drag_to(lp as i16 as i32, (lp >> 16) as i16 as i32, w, h);
                }
            });
            SetCursor(LoadCursorW(
                null_mut(),
                if hand { IDC_HAND } else { IDC_ARROW },
            ));
            if changed {
                repaint(hwnd);
            }
        }
        WM_LBUTTONDOWN => {
            reveal(hwnd);
            let mut id = Hit::None;
            let mut capture = false;
            let (_, h) = logical(hwnd);
            with(|p| {
                id = p.hit(x, y);
                if matches!(id, Hit::Seek | Hit::Volume) {
                    capture = true;
                    p.drag = id;
                    p.slide(id, x);
                }
                if id == Hit::None && y < h - if p.shown { 0 } else { BAR } {
                    if p.image {
                        p.anchor = Some((lp as i16 as i32, (lp >> 16) as i16 as i32));
                        capture = true;
                    } else if !p.music {
                        id = Hit::Play;
                    }
                }
            });
            if capture {
                SetCapture(hwnd);
            }
            do_action(hwnd, id);
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let (w, h) = bounds(hwnd);
            with(|p| {
                if msg == WM_LBUTTONUP && p.anchor.is_some() {
                    p.drag_to(lp as i16 as i32, (lp >> 16) as i16 as i32, w, h);
                }
                if p.drag == Hit::Volume {
                    let _ = std::fs::write(vol_path(), p.volume.to_string());
                }
                p.drag = Hit::None;
                p.anchor = None;
            });
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
        }
        WM_LBUTTONDBLCLK => {
            // A fast second click on a button arrives as DBLCLK instead of
            // LBUTTONDOWN; count it like any other click (e.g. zoom +/-).
            let mut pressed = Hit::None;
            with(|p| {
                pressed = p.hit(x, y);
                if matches!(pressed, Hit::Seek | Hit::Volume) {
                    p.drag = pressed;
                    p.slide(pressed, x);
                }
            });
            if matches!(pressed, Hit::Seek | Hit::Volume) {
                SetCapture(hwnd);
            } else if pressed != Hit::None {
                do_action(hwnd, pressed);
            }
            let mut content = None;
            let mut music=false;
            with(|p| {
                if p.hit(x, y) == Hit::None {
                    content = Some(p.image);music=p.music;
                }
            });
            match content {
                Some(true) => {
                    reveal(hwnd);
                    do_action(hwnd, Hit::Fit);
                }
                Some(false) if music=>{
                    if SAVED.get().is_some(){fullscreen(hwnd);}
                    if IsZoomed(hwnd)!=0 { ShowWindow(hwnd,SW_RESTORE); }
                    native_size(hwnd,(px(680,dpi),px(384,dpi)));
                }
                Some(false) => {
                    with(|p| p.action(Hit::Play));
                    fullscreen(hwnd);
                }
                None => {}
            }
        }
        WM_MOUSEWHEEL => {
            reveal(hwnd);
            let delta = (wp >> 16) as i16 as i32;
            let d = delta.signum();
            with(|p| {
                if p.image {
                    p.zoom_by(delta as f64 / 120.)
                } else {
                    p.change_vol(p.volume + 4 * d);
                    let _ = std::fs::write(vol_path(), p.volume.to_string());
                }
            });
            repaint(hwnd);
        }
        WM_CANCELMODE | WM_KILLFOCUS | WM_ENTERMENULOOP | WM_ENTERSIZEMOVE => {
            with(|p| {
                p.finish_music();
                p.arrows = ArrowHold::default();
            });
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_KEYUP if matches!(wp as u16, VK_LEFT | VK_RIGHT) => {
            let dir = if wp as u16 == VK_LEFT { -1 } else { 1 };
            let mut released = false;
            with(|p| released = p.arrows.release(dir));
            if released {
                with(|p| p.finish_music());
            }
        }
        WM_KEYDOWN => {
            reveal(hwnd);
            let key = wp as u16;
            if key == VK_ESCAPE {
                if SAVED.get().is_some() {
                    fullscreen(hwnd)
                } else {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            } else {
                let mut image = false;
                let mut music=false;
                with(|p| {image=p.image; music=p.music && p.gallery.count()>1 && GetKeyState(VK_CONTROL as i32)>=0;});
                if (image || music) && matches!(key, VK_LEFT | VK_RIGHT) {
                    if lp & (1 << 30) == 0 {
                        let dir = if key == VK_LEFT { -1 } else { 1 };
                        with(|p| p.arrows.press(dir, Instant::now()));
                        gallery::step(hwnd, dir);
                    }
                    return 0;
                }
                let cmd = match key {
                    VK_F | VK_F11 | VK_RETURN => Hit::Full,
                    VK_O if GetKeyState(VK_CONTROL as i32) < 0 => Hit::Open,
                    VK_SPACE if image => Hit::Fit,
                    VK_SPACE => Hit::Play,
                    VK_M => Hit::Mute,
                    VK_LEFT if music => Hit::Step(-1),
                    VK_RIGHT if music => Hit::Step(1),
                    VK_LEFT => Hit::Skip(-5),
                    VK_RIGHT => Hit::Skip(5),
                    VK_R if image => Hit::Rotate,
                    VK_OEM_PLUS | VK_ADD => Hit::Zoom(1),
                    VK_OEM_MINUS | VK_SUBTRACT => Hit::Zoom(-1),
                    VK_0 => Hit::Fit,
                    VK_UP | VK_DOWN => {
                        let d = if key == VK_UP { 1 } else { -1 };
                        if image {
                            Hit::Zoom(d)
                        } else {
                            with(|p| {
                                p.change_vol(p.volume + d * 4);
                                let _ = std::fs::write(vol_path(), p.volume.to_string());
                            });
                            Hit::None
                        }
                    }
                    _ => Hit::None,
                };
                do_action(hwnd, cmd);
            }
        }
        WM_DROPFILES => {
            let drop = wp as HDROP;
            for i in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0) {
                let mut buf = vec![0u16; 32768];
                let n = DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                if n > 0 {
                    let _ = open_one(
                        PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])),
                        i as usize,
                    );
                }
            }
            DragFinish(drop);
        }
        WM_CLOSE => {
            with(|p| {
                p.cache.stop();
                p.send(Action::Stop)
            });
            DestroyWindow(hwnd);
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            KillTimer(hwnd, 2);
            timeEndPeriod(1);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
pub fn show(path: PathBuf) -> Result<(), &'static str> {
    unsafe {
        let image = kind(&path) == 3;
        let (worker, bind) = engine::start_deferred(path.clone(), image);
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let class = wide("RustyMediaViewer");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.style = CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = Some(window);
        wc.hbrBackground = GetStockObject(BLACK_BRUSH);
        wc.hIcon = LoadIconW(instance, 1 as *const u16);
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        // mpv surfaces use a black-backed class instead of STATIC, whose
        // default background flashed white before the first frame or on resize.
        let surface_class = wide("RustyMediaSurface");
        let mut sc: WNDCLASSW = std::mem::zeroed();
        sc.hInstance = instance;
        sc.lpszClassName = surface_class.as_ptr();
        sc.lpfnWndProc = Some(DefWindowProcW);
        sc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        sc.hbrBackground = GetStockObject(BLACK_BRUSH);
        if RegisterClassW(&sc) == 0 {
            return Err("No se pudo registrar la superficie del visor.");
        }
        let title = wide(&format!(
            "{} — RustyMedia",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let audio = kind(&path) == 2;
        let w = px(if audio { 680 } else { 640 }, GetDpiForSystem()).min(sw - 50);
        let h = px(if audio { 384 } else { 360 }, GetDpiForSystem()).min(sh - 85);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP
                | WS_THICKFRAME
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | WS_MAXIMIZEBOX
                | WS_CLIPCHILDREN,
            (sw - w) / 2,
            (sh - h) / 2 - 10,
            w,
            h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err("No se pudo crear la ventana del visor.");
        }
        // GDI previews do not carry reliable alpha. Keep acrylic off the photo
        // client during the handoff to Direct3D, without changing menu styling.
        apply_window_theme(hwnd, !image);
        let (cw, ch) = bounds(hwnd);
        let surface = || {
            CreateWindowExW(
                0,
                surface_class.as_ptr(),
                null(),
                WS_CHILD | WS_CLIPCHILDREN | WS_DISABLED | WS_CLIPSIBLINGS,
                0,
                0,
                cw,
                ch.max(1),
                hwnd,
                null_mut(),
                instance,
                null(),
            )
        };
        let video = surface();
        if video.is_null() {
            return Err("No se pudo crear la superficie del visor.");
        }
        let volume = volume();
        let _ = bind.send((video as isize, volume));
        drop(bind);
        let gallery=gallery::Folder::new(&path,image||audio);
        let free = if image {
            (0..1).map(|_| surface()).filter(|v| !v.is_null()).collect()
        } else {
            vec![]
        };
        let cache = gallery::Cache::new(free, &path);
        PLAYER.with(|p| {
            p.replace(Some(Player {
                clock: grid::frame_clock(hwnd),
                scheduled: false,
                hz: 60,
                monitor: null_mut(),
                timeline: Timeline::default(),
                surface: None,
                music:audio,music_next:None,music_pending:None,previews:preview::Pool::new(audio,image,sw,sh),quick:None,preview_pending:None,
                path,
                worker,
                gallery,
                generation: 0,
                cache,
                window_live: false,
                video,
                status: Status::default(),
                volume,
                mute: false,
                image,
                arrows: ArrowHold::default(),
                zoom: 0.,
                angle: 0,
                pan: (0., 0.),
                anchor: None,
                hover: Hit::None,
                drag: Hit::None,
                shown: false,
                pinned: false,
                repeat: false,
                last_osd: Default::default(),
                remembered: false,
                fallback: 0,
                buttons: vec![],
            }))
        });
        timeBeginPeriod(1);
        display_changed(hwnd, true);
        request_frame(hwnd);
        // Idle fallback for asynchronous changes when no animation is running.
        SetTimer(hwnd, 1, 80, None);
        SetTimer(hwnd, 5, 1100, None);
        // Only reveal the window once the actual media or a useful error is available.
        SetTimer(hwnd, 7, 15000, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        PLAYER.with(|p| {
            if let Some(p) = p.take() {
                if p.fallback != 0 {
                    DeleteObject(p.fallback as HBITMAP);
                }
            }
        });
        CoUninitialize();
    }
    Ok(())
}
unsafe fn bounds(hwnd: HWND) -> (i32, i32) {
    let mut r = rect(0, 0, 0, 0);
    GetClientRect(hwnd, &mut r);
    (r.right, r.bottom)
}
fn fit_native((w,h):(i32,i32),maxw:i32,maxh:i32)->(i32,i32){
    let ratio=(maxw as f64/w.max(1) as f64).min(maxh as f64/h.max(1) as f64).min(1.);
    (((w as f64*ratio).round() as i32).max(1),((h as f64*ratio).round() as i32).max(1))
}
fn constrain(r:&mut RECT,edge:u32,(iw,ih):(i32,i32)){
    let mut w=(r.right-r.left).max(1);
    let mut h=(r.bottom-r.top).max(1);
    let aspect=iw as f64/ih as f64;
    let from_height=matches!(edge,WMSZ_TOP|WMSZ_BOTTOM);
    if from_height {h=h.max(64.min(ih));w=((h as f64*aspect).round() as i32).max(1);}
    else {w=w.max(80.min(iw));h=((w as f64/aspect).round() as i32).max(1);}
    if matches!(edge,WMSZ_LEFT|WMSZ_TOPLEFT|WMSZ_BOTTOMLEFT){r.left=r.right-w;}else{r.right=r.left+w;}
    if matches!(edge,WMSZ_TOP|WMSZ_TOPLEFT|WMSZ_TOPRIGHT){r.top=r.bottom-h;}else{r.bottom=r.top+h;}
}
#[test]
fn native_video(){
 assert_eq!(fit_native((640,360),1600,900),(640,360));
 assert_eq!(fit_native((3840,2160),1600,900),(1600,900));
 assert_eq!(fit_native((140,140),1600,900),(140,140));
 assert_eq!(fit_native((240,510),1600,900),(240,510));
 assert_eq!(fit_native((300,2400),1600,900),(113,900));
 let mut r=rect(10,10,500,170);
 constrain(&mut r,WMSZ_TOPRIGHT,(4,3));
 assert_eq!((r.right-r.left,r.bottom-r.top,r.bottom),(500,375,180));
}
impl Player{
    fn frame_size(&self)->(i32,i32){
        let (w,h)=self.status.dims;
        if self.angle%180==0 {(w,h)}else{(h,w)}
    }
}
unsafe fn surface_extent(hwnd: HWND, dims: (i32, i32)) -> (i32, i32) {
    if SAVED.get().is_some() || IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
        return bounds(hwnd);
    }
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return bounds(hwnd);
    }
    let r = mi.rcWork;
    fit_native(dims, r.right - r.left, r.bottom - r.top)
}
unsafe fn native_size(hwnd:HWND,dims:(i32,i32)){
    if dims.0<1||dims.1<1||IsZoomed(hwnd)!=0||IsIconic(hwnd)!=0{return}
    let mut mi:MONITORINFO=std::mem::zeroed();
    mi.cbSize=std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST),&mut mi)==0{return}
    let r=mi.rcWork;
    let (sw,sh)=(r.right-r.left,r.bottom-r.top);
    let (w,h)=fit_native(dims,sw,sh);
    let mut old=rect(0,0,0,0);
    GetWindowRect(hwnd,&mut old);
    let saved=SAVED.get();
    if let Some((prev,_))=saved {old=prev}
    let (cx,cy)=if IsWindowVisible(hwnd)==0{(r.left+sw/2,r.top+sh/2)}else{((old.left+old.right)/2,(old.top+old.bottom)/2)};
    let x=(cx-w/2).clamp(r.left,r.right-w);
    let y=(cy-h/2).clamp(r.top,r.bottom-h);
    if let Some((_,style))=saved{SAVED.set(Some((rect(x,y,w,h),style)));return;}
    if old.right-old.left!=w||old.bottom-old.top!=h||x!=old.left||y!=old.top{
        SetWindowPos(hwnd,null_mut(),x,y,w,h,SWP_NOZORDER|SWP_NOACTIVATE);
    }
}
unsafe fn size_video(hwnd: HWND) {
    let (w, h) = bounds(hwnd);
    let mut child = null_mut();
    with(|p| child = p.video);
    if !child.is_null() {
        MoveWindow(child, 0, 0, w.max(1), h.max(1), 1);
        repaint(hwnd);
    }
    refresh(hwnd);
}
unsafe fn fullscreen(hwnd: HWND) {
    if let Some((r, style)) = SAVED.take() {
        HIDE.set(false);
        KillTimer(hwnd, 2);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);
        SetWindowPos(
            hwnd,
            null_mut(),
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_FRAMECHANGED | SWP_NOZORDER,
        );
    } else {
        let mut r = rect(0, 0, 0, 0);
        GetWindowRect(hwnd, &mut r);
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return;
        }
        SAVED.set(Some((r, style)));
        let m = mi.rcMonitor;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW as isize));
        SetWindowPos(
            hwnd,
            HWND_TOP,
            m.left,
            m.top,
            m.right - m.left,
            m.bottom - m.top,
            SWP_FRAMECHANGED,
        );
        SetTimer(hwnd, 2, 2400, None);
    }
    sync_corners(hwnd);
    size_video(hwnd);
}
impl Player {
    fn send(&self, a: Action) {
        let _ = self.worker.tx.send(a);
    }
    fn hit(&self, x: i32, y: i32) -> Hit {
        self.buttons
            .iter()
            .rev()
            .find(|(_, r)| inside(r, x, y))
            .map_or(Hit::None, |a| a.0)
    }
    fn change_vol(&mut self, v: i32) {
        self.volume = v.clamp(0, 100);
        self.mute = false;
        self.send(Action::Mute(false));
        self.send(Action::Volume(self.volume));
    }
    fn slide(&mut self, hit: Hit, x: i32) {
        if let Some((_, r)) = self.buttons.iter().find(|(id, _)| *id == hit) {
            let f = ((x - r.left) as f64 / (r.right - r.left).max(1) as f64).clamp(0., 1.);
            if hit == Hit::Volume {
                self.change_vol((f * 100.).round() as i32)
            }
            if hit == Hit::Seek && self.status.len > 0. {
                self.status.pos = f * self.status.len;
                self.timeline = Timeline { position: self.status.pos, ..Default::default() };
                self.send(Action::Seek(self.status.pos));
            }
        }
    }
    fn finish_music(&mut self) {
        // Load, once, the track last shown while an arrow was held.
        if let Some(next) = self.music_pending.take() {
            if next != self.path {
                self.generation += 1;
                self.worker.load(next.clone(), self.generation);
                self.music_next = Some(next);
            }
        }
    }
    fn zoom_by(&mut self, steps: f64) {
        let next = (self.zoom + steps * 0.25).clamp(-3., 5.);
        let next = if next.abs() < 1e-8 { 0. } else { next };
        if next != self.zoom {
            self.zoom = next;
            self.worker.zoom_to(next);
        }
    }
    fn action(&mut self, hit: Hit) {
        match hit {
            Hit::Play if !self.image => self.send(Action::Play),
            Hit::Skip(n) => self.send(Action::Skip(n)),
            Hit::Zoom(n) => self.zoom_by(n as f64),
            Hit::Fit => {
                self.zoom = 0.;
                self.pan = (0., 0.);
                self.worker.zoom_to(0.);
                self.worker.move_to(0., 0.);
            }
            Hit::Rotate => {
                self.angle = (self.angle + 90) % 360;
                self.send(Action::Rotate(self.angle));
            }
            Hit::Loop => {
                self.repeat = !self.repeat;
                self.send(Action::Loop(self.repeat));
                if self.repeat && self.status.ended {
                    self.send(Action::Play);
                }
            }
            Hit::Mute => {
                self.mute = !self.mute;
                self.send(Action::Mute(self.mute));
            }
            _ => {}
        }
    }
    unsafe fn button(&mut self, c: &Canvas, hit: Hit, x: i32, y: i32, glyph: &str, primary: bool) {
        let r = rect(x - 20, y - 20, 40, 40);
        self.buttons.push((hit, r));
        let accent = primary || (hit == Hit::Loop && self.repeat);
        if accent || hit == self.hover {
            c.fill(
                r,
                if accent {
                    if hit == self.hover {
                        0xffb578
                    } else {
                        ORANGE
                    }
                } else {
                    0x393a40
                },
                40,
            );
        }
        c.icon(
            x - 20,
            y - 20,
            40,
            40,
            glyph,
            if primary { 19 } else { 17 },
            if accent { 0x231a12 } else { WHITE },
        );
    }
    unsafe fn track(&mut self, c: &Canvas, id: Hit, x: i32, y: i32, w: i32, progress: f64) {
        let r = rect(x, y - 9, w, 19);
        self.buttons.push((id, r));
        let px = (progress.clamp(0., 1.) * w as f64) as i32;
        c.fill(rect(x, y - 2, w, 4), 0x74757b, 4);
        if px > 0 {
            c.fill(rect(x, y - 2, px, 4), ORANGE, 4);
        }
        let d = if self.hover == id || self.drag == id {
            14
        } else {
            10
        };
        c.fill(rect(x + px - d / 2, y - d / 2, d, d), ORANGE, d);
    }
    unsafe fn paint_seek(&mut self, c: &Canvas, w: i32, h: i32, track: i32) {
        self.track(
            c,
            Hit::Seek,
            20,
            track,
            w - 40,
            self.timeline.position / self.status.len.max(0.01),
        );
        if h > 210 {
            // Skip formatting/painting a label outside the paint clip (the
            // narrow progress rect ends at track+10, above both labels).
            let elapsed = rect(20, track + 24, 80, 24);
            let elapsed_px = RECT {
                left: c.p(elapsed.left),
                top: c.p(elapsed.top),
                right: c.p(elapsed.right),
                bottom: c.p(elapsed.bottom),
            };
            if RectVisible(c.0, &elapsed_px) != 0 {
                c.label(
                    elapsed,
                    &time(self.timeline.position),
                    12,
                    MUTED,
                    false,
                    false,
                );
            }
            let total = rect(w - 90, track + 24, 80, 24);
            let total_px = RECT {
                left: c.p(total.left),
                top: c.p(total.top),
                right: c.p(total.right),
                bottom: c.p(total.bottom),
            };
            if RectVisible(c.0, &total_px) != 0 {
                c.label(
                    total,
                    &time(self.status.len),
                    12,
                    MUTED,
                    false,
                    true,
                );
            }
        }
    }
    unsafe fn paint(&mut self, c: &Canvas, w: i32, h: i32) {
        self.buttons.clear();
        let shown: &Path = self
            .music_pending
            .as_deref()
            .unwrap_or(&self.path);
        let name = shown
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let visible_path: &Path = if self.music_pending.is_some() {
            shown
        } else if self.image && self.cache.pending() && self.quick.is_some() {
            self.gallery.neighbor(0).unwrap_or(&self.path)
        } else {
            &self.path
        };
        let mut file = visible_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if self.music && self.gallery.count()>1 {file=format!("{} / {}    ·    {}",self.gallery.index(),self.gallery.count(),file);}
        if self.image {
            FillRect(c.0, &rect(0, 0, c.p(w + 2), c.p(h + 2)), GetStockObject(BLACK_BRUSH));
        } else {
            c.fill(rect(0, 0, w + 2, h + 2), 0x212225, 0);
        }
        if self.image && self.fallback != 0 && !(self.cache.pending() && self.quick.is_some()) {
            preview::stretch(c.0,self.fallback,c.p(w),c.p(h));
        } else if self.image && !self.shown {
            if let Some(q) = &self.quick {
                preview::stretch(c.0, q.handle, c.p(w), c.p(h));
            }
        }
        c.label(rect(18, 0, w - 230, 42), &file, 13, WHITE, false, false);
        for (id, x, glyph) in [
            (
                Hit::Pin,
                w - 189,
                if self.pinned { "\u{e77a}" } else { "\u{e718}" },
            ),
            (Hit::Reveal, w - 155, "\u{e838}"),
            (Hit::More, w - 121, "\u{e712}"),
            (Hit::Min, w - 86, "\u{e921}"),
            (
                Hit::Full,
                w - 53,
                if SAVED.get().is_some() {
                    "\u{e73f}"
                } else {
                    "\u{e740}"
                },
            ),
            (Hit::Close, w - 19, "\u{e8bb}"),
        ] {
            let r = rect(x - 15, 5, 30, 30);
            self.buttons.push((id, r));
            if self.hover == id {
                c.fill(r, if id == Hit::Close { 0xc42b1c } else { 0x393a40 }, 30);
            }
            c.icon(
                x - 16,
                3,
                32,
                34,
                glyph,
                14,
                if id == Hit::Close && self.hover == id {
                    0xfefefe
                } else {
                    WHITE
                },
            );
        }
        if (self.image||self.music) && self.gallery.count() > 1 {
            for (id, x, symbol) in [
                (Hit::Step(-1), 24, "\u{e76b}"),
                (Hit::Step(1), w - 24, "\u{e76c}"),
            ] {
                let cy=if self.music {(h-64)/2}else{h/2};
                let x=if x==24{26}else{w-26};
                self.buttons.push((id,rect(x-20,cy-20,40,40)));
                c.fill(rect(x-17,cy-17,34,34),if self.hover==id{0x393a40}else{0x17181b},34);
                c.icon(x-17,cy-17,34,34,symbol,15,WHITE);
            }
        }
        if self.fallback != 0 && self.image {
            return;
        }
        if let Some(msg) = self.status.error.as_deref() {
            c.label(
                rect(12, h / 2 - 24, w - 24, 48),
                tr(msg),
                14,
                WHITE,
                false,
                true,
            );
            return;
        }
        if !self.status.ready || self.image {
            return;
        }
        let y = h - 36;
        let track = (h - 112).max(60);
        let info = if self.music_pending.is_some() {
            None
        } else {
            self.status.info.as_deref()
        };
        let title = info
            .map(|v| v.title.as_str())
            .filter(|v| !v.is_empty())
            .unwrap_or(&name);
        // Al maximizar, la portada y los textos crecen con el alto disponible.
        let scale = ((track as f64) / 430.0).clamp(1.0, 2.0);
        let cap = (188.0 * scale).round() as i32;
        let size = (track - 76).clamp(0, cap).min((w-126)/3);
        if size >= 76 {
            let top = 46 + (track - 52 - size) / 2;
            let margin=if self.gallery.count()>1{62}else{32};
            let r=rect(margin,top,size,size);
            if let Some(cover)=self.previews.get(self.music_pending.as_deref().unwrap_or(&self.path)){
                c.image(r,cover.handle);
            }else{
                let d=size;
                let cx=margin+d/2;
                let cy=top+d/2;
                let circle=|n:i32,col| { c.fill(rect(cx-n/2,cy-n/2,n,n),col,n); };
                circle(d,0x38383f);
                circle(d-2,0x17171c);
                for f in [92,85,81,74,67,61]{
                    let n=d*f/100;
                    circle(n,0x303037);circle(n-2,0x19191f);
                }
                circle(d*46/100,ORANGE);
                c.icon(margin,top,d,d,ICONS[2],(d/5).max(15),0x231a12);
            }
            let left=margin+size+26;
            let room=w-left-margin;
            let mut lines = vec![(
                title.to_string(),
                ((if w > 550 { 26.0 } else { 19.0 }) * scale) as i32,
                WHITE,
                true,
                (40.0 * scale) as i32,
            )];
            if let Some(m) = info {
                if !m.artist.is_empty() {
                    lines.push((
                        m.artist.clone(),
                        (17.0 * scale) as i32,
                        ORANGE,
                        true,
                        (29.0 * scale) as i32,
                    ));
                }
                let album = m.album_line();
                if !album.is_empty() {
                    lines.push((album, (14.0 * scale) as i32, WHITE, false, (26.0 * scale) as i32));
                }
                if !m.technical.is_empty() {
                    lines.push((
                        m.technical.clone(),
                        (13.0 * scale) as i32,
                        MUTED,
                        false,
                        (32.0 * scale) as i32,
                    ));
                }
            }
            while lines.iter().map(|v| v.4).sum::<i32>() > track - 56 && lines.len() > 1 {
                lines.pop();
            }
            let mut ty = top + (size - lines.iter().map(|v| v.4).sum::<i32>()) / 2;
            for (label, sz, col, bold, ht) in lines {
                c.label(rect(left, ty, room, ht), &label, sz, col, bold, false);
                ty += ht;
            }
        } else if h > 215 {
            c.label(rect(52, 44, w - 104, 32), title, 17, WHITE, true, true);
        }
        self.paint_seek(c,w,h,track);
        self.button(c, Hit::Loop, 36, y, "\u{e8ee}", false);
        self.button(c, Hit::Skip(-10), w / 2 - 52, y, "\u{e892}", false);
        self.button(
            c,
            Hit::Play,
            w / 2,
            y,
            if self.status.ended || self.status.paused {
                "\u{e768}"
            } else {
                "\u{e769}"
            },
            true,
        );
        self.button(c, Hit::Skip(10), w / 2 + 52, y, "\u{e893}", false);
        self.button(
            c,
            Hit::Mute,
            if w >= 440 { w - 130 } else { w - 36 },
            y,
            if self.mute || self.volume == 0 {
                "\u{e74f}"
            } else {
                "\u{e767}"
            },
            false,
        );
        if w >= 440 {
            self.track(
                c,
                Hit::Volume,
                w - 104,
                y,
                84,
                if self.mute {
                    0.
                } else {
                    self.volume as f64 / 100.
                },
            );
            c.label(
                rect(w - 104, y + 13, 84, 16),
                &format!("{}%", if self.mute { 0 } else { self.volume }),
                12,
                MUTED,
                false,
                true,
            );
        } else {
            c.label(
                rect(w - 100, y - 11, 40, 22),
                &format!("{}%", if self.mute { 0 } else { self.volume }),
                12,
                MUTED,
                false,
                true,
            );
        }
    }
}
