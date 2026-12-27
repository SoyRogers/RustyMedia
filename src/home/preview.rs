use super::*;
// Precarga de vistas rápidas: hasta diez imágenes cercanas decodificadas al tamaño de
// pantalla en segundo plano, para que al mantener pulsada la flecha el cambio sea
// inmediato. La resolución completa sigue llegando por las superficies de mpv
// (la actual y las dos cercanas); al detenerse, el visor la completa solo.
const CAP: usize = 4;

pub(super) struct Picture {
    pub handle: isize,
}
impl Drop for Picture {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                DeleteObject(self.handle as HBITMAP);
            }
        }
    }
}
struct Entry {
    path: PathBuf,
    stamp: Option<super::gallery::Stamp>,
    pic: std::sync::Arc<Picture>,
}
pub(super) struct Pool {
    enabled: bool,
    tx: std::sync::mpsc::Sender<(PathBuf, Option<super::gallery::Stamp>)>,
    rx: std::sync::mpsc::Receiver<(PathBuf, Option<super::gallery::Stamp>, isize)>,
    cache: Vec<Entry>,
    inflight: std::collections::HashSet<PathBuf>,
    failed: Vec<(PathBuf, Option<super::gallery::Stamp>)>,
    want_order: Vec<PathBuf>,
}
impl Pool {
    pub fn new(audio: bool, image: bool, sw: i32, sh: i32) -> Self {
        let (tx, rx) =
            std::sync::mpsc::channel::<(PathBuf, Option<super::gallery::Stamp>)>();
        let (rtx, rrx) =
            std::sync::mpsc::channel::<(PathBuf, Option<super::gallery::Stamp>, isize)>();
        let enabled = audio || image;
        if enabled {
            let shared = std::sync::Arc::new(std::sync::Mutex::new(rx));
            // Neighbour previews are navigation aids. Keep them below the
            // current full-resolution mpv surface so ten cached images do not
            // duplicate hundreds of megabytes of source pixels.
            let max_w = sw.min(960).max(1);
            let max_h = sh.min(600).max(1);
            for _ in 0..2 {
                let shared = shared.clone();
                let rtx = rtx.clone();
                std::thread::spawn(move || unsafe {
                    CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
                    loop {
                        let job = match shared.lock().unwrap_or_else(|e| e.into_inner()).recv() {
                            Ok(j) => j,
                            Err(_) => break,
                        };
                        let (path, stamp) = job;
                        let handle = if audio {
                            super::super::thumbnail(&path)
                        } else {
                            let b = decode_image(&path, max_w, max_h);
                            if b != 0 {
                                b
                            } else {
                                super::super::thumbnail(&path)
                            }
                        };
                        if rtx.send((path, stamp, handle)).is_err() {
                            break;
                        }
                    }
                    CoUninitialize();
                });
            }
        }
        Self {
            enabled,
            tx,
            rx: rrx,
            cache: vec![],
            inflight: Default::default(),
            failed: vec![],
            want_order: vec![],
        }
    }
    pub fn get(&self, path: &Path) -> Option<std::sync::Arc<Picture>> {
        let stamp = super::gallery::stamp(path);
        self.cache
            .iter()
            .find(|e| e.path == path && e.stamp == stamp)
            .map(|e| e.pic.clone())
    }
    pub fn want(&mut self, paths: Vec<PathBuf>) {
        if !self.enabled {
            return;
        }
        self.want_order = paths.clone();
        for (index, p) in paths.into_iter().enumerate() {
            // Validate the actual destination, not every cached neighbour on each key.
            if self.inflight.contains(&p) || (index > 0 && self.cache.iter().any(|e| e.path == p)) {
                continue;
            }
            let stamp = super::gallery::stamp(&p);
            if self.cache.iter().any(|e| e.path == p && e.stamp == stamp) {
                continue;
            }
            if stamp.is_none() && !super::gallery::local(&p) {
                continue;
            }
            if self.failed.contains(&(p.clone(), stamp)) {
                continue;
            }
            self.inflight.insert(p.clone());
            if let Err(e) = self.tx.send((p, stamp)) {
                self.inflight.remove(&e.0.0);
            }
        }
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok((path, stamp, handle)) = self.rx.try_recv() {
            changed = true;
            self.inflight.remove(&path);
            if handle == 0 {
                self.failed.push((path, stamp));
                continue;
            }
            self.failed.retain(|(p, s)| !(&path == p && *s == stamp));
            let pic = std::sync::Arc::new(Picture { handle });
            if let Some(e) = self.cache.iter_mut().find(|e| e.path == path) {
                e.stamp = stamp;
                e.pic = pic;
            } else {
                self.cache.push(Entry {
                    path: path.clone(),
                    stamp,
                    pic,
                });
            }
            while self.cache.len() > CAP {
                let victim = self.cache.iter().enumerate()
                    .max_by_key(|(_, e)| self.want_order.iter().position(|p| p == &e.path)
                        .unwrap_or(usize::MAX))
                    .map(|(i, _)| i).unwrap_or(0);
                self.cache.remove(victim);
            }
        }
        changed
    }
}
impl Player {
    pub(super) fn plan(&mut self, dir: i32) {
        // Tras go(), la posición de la galería ya es el destino del paso.
        let target = self
            .gallery
            .neighbor(0)
            .map(|p| p.to_owned())
            .unwrap_or_else(|| self.path.clone());
        if self.music {
            let mut wants = vec![target.clone()];
            for d in [1, -1, 2, -2, 3, -3] {
                if let Some(p) = self.gallery.neighbor(d) {
                    wants.push(p.to_owned());
                }
            }
            self.previews.want(wants);
            self.quick = self.previews.get(&target);
            return;
        }
        if !self.image {
            return;
        }
        self.quick = self.previews.get(&target);
        if !self.window_live {
            // Do not compete with the first frame; update() reruns plan()
            // with this direction once it is ready. Navigation itself
            // (gallery::step) has already been applied by the caller.
            self.preview_pending = Some(dir);
            return;
        }
        self.preview_pending = None;
        let seq: [i32; 10] = if dir < 0 {
            [-1, 1, -2, 2, -3, 3, -4, 4, -5, 5]
        } else {
            [1, -1, 2, -2, 3, -3, 4, -4, 5, -5]
        };
        // mpv already displays this photo: spend the CAP slots on neighbours.
        let mut wants = if self.shown && target == self.path {
            vec![]
        } else {
            vec![target.clone()]
        };
        for d in seq {
            if let Some(p) = self.gallery.neighbor(d) {
                // In a small folder a wrapped neighbour can be target again.
                if p != target.as_path() && !wants.iter().any(|path| path == p) {
                    wants.push(p.to_owned());
                }
                if wants.len() == CAP { break; }
            }
        }
        self.previews.want(wants);
    }
}
pub(super) fn bitmap_size(hbmp: isize) -> (i32, i32) {
    unsafe {
        let mut m: BITMAP = std::mem::zeroed();
        if GetObjectW(
            hbmp as HBITMAP,
            std::mem::size_of::<BITMAP>() as i32,
            (&mut m as *mut BITMAP).cast(),
        ) == 0
        {
            return (0, 0);
        }
        (m.bmWidth, m.bmHeight)
    }
}
pub(super) unsafe fn stretch(dc: HDC, hbmp: isize, w: i32, h: i32) {
    if hbmp == 0 || w < 1 || h < 1 {
        return;
    }
    let (bw, bh) = bitmap_size(hbmp);
    if bw < 1 || bh < 1 {
        return;
    }
    let mem = CreateCompatibleDC(dc);
    if mem.is_null() {
        return;
    }
    let old = SelectObject(mem, hbmp as HBITMAP);
    SetStretchBltMode(dc, HALFTONE);
    let mut pt = POINT { x: 0, y: 0 };
    SetBrushOrgEx(dc, 0, 0, &mut pt);
    // Clean black background and aspect-preserving fit, so a quick preview
    // of an image with a different aspect shows no outline or distortion.
    let (dw, dh) = preview_fit(bw, bh, w, h);
    if dw != w || dh != h {
        FillRect(dc, &rect(0, 0, w, h), GetStockObject(BLACK_BRUSH));
    }
    StretchBlt(dc, (w - dw) / 2, (h - dh) / 2, dw, dh, mem, 0, 0, bw, bh, SRCCOPY);
    SelectObject(mem, old);
    DeleteDC(mem);
}
fn preview_fit(bw: i32, bh: i32, w: i32, h: i32) -> (i32, i32) {
    let scale = (w as f64 / bw as f64).min(h as f64 / bh as f64);
    (((bw as f64 * scale).round() as i32).clamp(1, w),
     ((bh as f64 * scale).round() as i32).clamp(1, h))
}
#[test]
fn preview_respects_changing_aspect() {
    assert_eq!(preview_fit(240, 510, 510, 220), (104, 220));
    assert_eq!(preview_fit(510, 220, 240, 510), (240, 104));
    assert_eq!(preview_fit(140, 140, 140, 140), (140, 140));
    assert_eq!(preview_fit(8192, 1, 24, 32), (24, 1));
}
unsafe fn decode_image(path: &Path, max_w: i32, max_h: i32) -> isize {
    if !super::super::graphics_available() {
        return 0;
    }
    let mut img = null_mut();
    if GdipLoadImageFromFile(wide(&path.to_string_lossy()).as_ptr(), &mut img) != 0 {
        return 0;
    }
    let (mut w, mut h) = (0, 0);
    GdipGetImageWidth(img, &mut w);
    GdipGetImageHeight(img, &mut h);
    let mut bmp = null_mut();
    if (w as i32) > max_w || (h as i32) > max_h {
        let f = (max_w as f64 / w.max(1) as f64)
            .min(max_h as f64 / h.max(1) as f64)
            .min(1.);
        let mut small = null_mut();
        if GdipGetImageThumbnail(
            img,
            (w as f64 * f).max(1.) as u32,
            (h as f64 * f).max(1.) as u32,
            &mut small,
            0,
            0,
        ) == 0
        {
            GdipCreateHBITMAPFromBitmap(small, &mut bmp, 0xff292a30);
            GdipDisposeImage(small);
        }
    } else {
        GdipCreateHBITMAPFromBitmap(img, &mut bmp, 0xff292a30);
    }
    GdipDisposeImage(img);
    bmp as isize
}
