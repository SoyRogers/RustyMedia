use super::*;
use std::rc::Rc;
// Source bitmaps are owned by the library for its lifetime. Keep only a bounded
// working set of resampled pixels so wheel and hover frames reuse the same cards.
type FrameKey = (isize, i32, i32);
#[derive(Default)]
struct Frames {
    pixels: usize,
    by_size: HashMap<FrameKey, Rc<[u32]>>,
    order: std::collections::VecDeque<FrameKey>,
}
impl Frames {
    fn purge(&mut self, handle: isize) {
        if handle == 0 {
            return;
        }
        let dead: Vec<_> = self
            .by_size
            .keys()
            .filter(|k| k.0 == handle)
            .copied()
            .collect();
        if dead.is_empty() {
            return;
        }
        for k in dead {
            if let Some(p) = self.by_size.remove(&k) {
                self.pixels -= p.len();
            }
        }
        self.order.retain(|k| k.0 != handle);
    }
    fn insert(&mut self, key: FrameKey, data: Rc<[u32]>) {
        const LIMIT: usize = 6 * 1024 * 1024;
        if data.len() > LIMIT {
            return;
        }
        if let Some(old) = self.by_size.remove(&key) {
            self.pixels -= old.len();
            self.order.retain(|k| *k != key);
        }
        while self.pixels + data.len() > LIMIT {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            if let Some(p) = self.by_size.remove(&old) {
                self.pixels -= p.len()
            }
        }
        self.pixels += data.len();
        self.by_size.insert(key, data);
        self.order.push_back(key);
    }
}
thread_local! {static FRAMES:RefCell<Frames>=RefCell::new(Frames::default());}
// Drop every resampled frame derived from a deleted source handle, so a
// recycled HBITMAP value can never alias another file's pixels.
pub(super) fn purge_handle(handle: isize) {
    FRAMES.with_borrow_mut(|f| f.purge(handle));
}

// Keep single-channel masks, not font or GDI handles. Color, background,
// clip and position remain independent for hover and the moving sidebar.
type GlyphKey = (String, i32, i32, i32, bool, bool, bool);
#[derive(Default)]
struct GlyphCache {
    bytes: usize,
    masks: HashMap<GlyphKey, Rc<[u8]>>,
    order: std::collections::VecDeque<GlyphKey>,
}
impl GlyphCache {
    fn insert(&mut self, key: GlyphKey, mask: Rc<[u8]>) {
        const LIMIT: usize = 4 * 1024 * 1024;
        if mask.len() > LIMIT || key.0.len() > 1024 {
            return;
        }
        while self.bytes + mask.len() > LIMIT || self.order.len() >= 512 {
            let Some(old) = self.order.pop_front() else {
                break;
            };
            if let Some(data) = self.masks.remove(&old) {
                self.bytes -= data.len();
            }
        }
        self.bytes += mask.len();
        self.order.push_back(key.clone());
        self.masks.insert(key, mask);
    }
}
thread_local! {static GLYPHS: RefCell<GlyphCache> = RefCell::new(GlyphCache::default());}

// All UI layers use premultiplied BGRA. Coverage is independent of theme colors.
fn mix(a: u32, b: u32, k: u32) -> u32 {
    if k == 255 {
        return b;
    }
    if k == 0 {
        return a;
    }
    let channel =
        |shift: u32| (((a >> shift) & 255) * (255 - k) + ((b >> shift) & 255) * k + 127) / 255;
    channel(0) | (channel(8) << 8) | (channel(16) << 16) | (channel(24) << 24)
}
pub(super) fn paint_color(c: u32) -> u32 {
    let alpha = if THEME.get().glass {
        match c {
            0x202124 => 88,
            0x212225 => 164,
            0x17181b => 123,
            0x191a1d => 82,
            _ => 255,
        }
    } else {
        255
    };
    mix(0, tone(c) | 0xff000000, alpha)
}
pub(super) struct Buffer {
    pub(super) dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    ptr: *mut u32,
    w: i32,
    h: i32,
}
impl Buffer {
    pub(super) unsafe fn new(w: i32, h: i32) -> Option<Self> {
        if w < 1 || h < 1 {
            return None;
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut data = null_mut();
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut data, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, bmp);
        Some(Self {
            dc,
            bmp,
            old,
            ptr: data.cast(),
            w,
            h,
        })
    }
    unsafe fn read(&self) -> &[u32] {
        GdiFlush();
        std::slice::from_raw_parts(self.ptr, (self.w * self.h) as usize)
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

fn coverage(x: i32, y: i32, w: i32, h: i32, rad: f32) -> u32 {
    let u = (rad - (x.min(w - 1 - x) as f32 + 0.5)).max(0.);
    let v = (rad - (y.min(h - 1 - y) as f32 + 0.5)).max(0.);
    if u == 0. || v == 0. {
        return 255;
    }
    ((rad + 0.5 - (u * u + v * v).sqrt()).clamp(0., 1.) * 255.).round() as u32
}
impl Canvas {
    pub(super) fn p(&self, v: i32) -> i32 {
        px(v, self.1)
    }
    fn scaled(&self, r: RECT) -> RECT {
        RECT {
            left: self.p(r.left),
            right: self.p(r.right),
            top: self.p(r.top),
            bottom: self.p(r.bottom),
        }
    }
    // The window, viewer and popup use top-down DIBs. Clip in device pixels.
    unsafe fn pixels(&self, r: RECT, mut row: impl FnMut(i32, i32, &mut [u32])) {
        let mut info: BITMAP = std::mem::zeroed();
        if GetObjectW(
            GetCurrentObject(self.0, OBJ_BITMAP as u32),
            std::mem::size_of::<BITMAP>() as i32,
            (&mut info as *mut BITMAP).cast(),
        ) == 0
            || info.bmBits.is_null()
            || info.bmBitsPixel != 32
        {
            return;
        }
        let mut clip = rect(0, 0, 0, 0);
        GetClipBox(self.0, &mut clip);
        let left = r.left.max(clip.left).max(0);
        let right = r.right.min(clip.right).min(info.bmWidth);
        if right <= left {
            return;
        }
        GdiFlush();
        for y in r.top.max(clip.top).max(0)..r.bottom.min(clip.bottom).min(info.bmHeight) {
            let line = info
                .bmBits
                .cast::<u32>()
                .add((y * (info.bmWidthBytes / 4) + left) as usize);
            row(
                left - r.left,
                y - r.top,
                std::slice::from_raw_parts_mut(line, (right - left) as usize),
            );
        }
    }
    pub(super) unsafe fn fill(&self, r: RECT, c: u32, diameter: i32) {
        let r = self.scaled(r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let rad = self.p(diameter).min(w).min(h) as f32 * 0.5;
        let col = paint_color(c);
        self.pixels(r, |x, y, line| {
            if rad <= 0.5 || (y.min(h - 1 - y) as f32) >= rad {
                line.fill(col);
                return;
            }
            for (i, p) in line.iter_mut().enumerate() {
                *p = mix(*p, col, coverage(x + i as i32, y, w, h, rad));
            }
        });
    }
    pub(super) unsafe fn label(
        &self,
        r: RECT,
        s: &str,
        size: i32,
        c: u32,
        bold: bool,
        center: bool,
    ) {
        self.glyph_run(r, s, size, c, bold, center, false)
    }
    pub(super) unsafe fn icon(&self, x: i32, y: i32, w: i32, h: i32, s: &str, sz: i32, c: u32) {
        self.glyph_run(rect(x, y, w, h), s, sz, c, false, true, true)
    }
    unsafe fn glyph_run(
        &self,
        r: RECT,
        s: &str,
        size: i32,
        c: u32,
        bold: bool,
        center: bool,
        icon: bool,
    ) {
        if s.is_empty() {
            return;
        }
        let r = self.scaled(r);
        if RectVisible(self.0, &r) == 0 {
            return;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let key = (s.to_owned(), w, h, self.p(size), bold, center, icon);
        let col = tone(c) | 0xff000000;
        if let Some(alpha) = GLYPHS.with_borrow(|g| g.masks.get(&key).cloned()) {
            self.blit_text(r, &alpha, col);
            return;
        }
        let n = if icon { 3 } else { 1 };
        let Some(mask) = Buffer::new(w * n, h * n) else {
            return;
        };
        let family = if icon {
            "Segoe Fluent Icons"
        } else {
            ui_font()
        };
        let font = CreateFontW(
            -self.p(size) * n,
            0,
            0,
            0,
            if bold { 600 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            wide(family).as_ptr(),
        );
        let prev = SelectObject(mask.dc, font);
        PatBlt(mask.dc, 0, 0, w * n, h * n, BLACKNESS);
        SetTextColor(mask.dc, 0xffffff);
        SetBkMode(mask.dc, TRANSPARENT as i32);
        let mut boxr = rect(0, 0, w * n, h * n);
        DrawTextW(
            mask.dc,
            wide(s).as_ptr(),
            -1,
            &mut boxr,
            DT_VCENTER
                | DT_SINGLELINE
                | DT_NOPREFIX
                | if icon { 0 } else { DT_END_ELLIPSIS }
                | if center { DT_CENTER } else { 0 },
        );
        SelectObject(mask.dc, prev);
        DeleteObject(font);
        let data = mask.read();
        let alpha: Rc<[u8]> = if n == 1 {
            data.iter().map(|&v| v as u8).collect()
        } else {
            let stride = mask.w as usize;
            let mut result = Vec::with_capacity((w * h) as usize);
            for rows in data.chunks_exact(3 * stride) {
                for x in (0..stride).step_by(3) {
                    let mut sum = 0;
                    for off in [x, x + stride, x + 2 * stride] {
                        sum += (rows[off] & 255) + (rows[off + 1] & 255) + (rows[off + 2] & 255);
                    }
                    result.push(((sum + 4) / 9) as u8);
                }
            }
            result.into()
        };
        self.blit_text(r, &alpha, col);
        GLYPHS.with_borrow_mut(|g| g.insert(key, alpha));
    }
    unsafe fn blit_text(&self, r: RECT, alpha: &[u8], col: u32) {
        let w = r.right - r.left;
        self.pixels(r, |x, y, line| {
            let start = (y * w + x) as usize;
            for (p, &a) in line.iter_mut().zip(&alpha[start..]) {
                if a != 0 {
                    *p = mix(*p, col, a as u32);
                }
            }
        });
    }
    pub(super) unsafe fn image(&self, r: RECT, b: isize) {
        let r = self.scaled(r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let key = (b, w, h);
        if let Some(frame) = FRAMES.with_borrow(|f| f.by_size.get(&key).cloned()) {
            self.blit_image(r, &frame);
            return;
        }
        let bmp = b as HBITMAP;
        let mut m: BITMAP = std::mem::zeroed();
        GetObjectW(
            bmp,
            std::mem::size_of::<BITMAP>() as i32,
            (&mut m as *mut BITMAP).cast(),
        );
        if m.bmWidth < 1 || m.bmHeight < 1 {
            return;
        }
        let Some(dst) = Buffer::new(w, h) else { return };
        let scale = (w as f32 / m.bmWidth as f32).max(h as f32 / m.bmHeight as f32);
        let sw = ((w as f32 / scale).round() as i32).clamp(1, m.bmWidth);
        let sh = ((h as f32 / scale).round() as i32).clamp(1, m.bmHeight);
        let src = CreateCompatibleDC(self.0);
        let prev = SelectObject(src, bmp);
        SetStretchBltMode(dst.dc, HALFTONE);
        SetBrushOrgEx(dst.dc, 0, 0, null_mut());
        let ok = StretchBlt(
            dst.dc,
            0,
            0,
            w,
            h,
            src,
            (m.bmWidth - sw) / 2,
            (m.bmHeight - sh) / 2,
            sw,
            sh,
            SRCCOPY,
        );
        SelectObject(src, prev);
        DeleteDC(src);
        if ok == 0 {
            return;
        }
        let data: Rc<[u32]> = Rc::from(dst.read());
        self.blit_image(r, &data);
        FRAMES.with_borrow_mut(|f| f.insert(key, data));
    }
    unsafe fn blit_image(&self, r: RECT, data: &[u32]) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let radius = self.p(8) as f32;
        self.pixels(r, |x, y, line| {
            for (i, p) in line.iter_mut().enumerate() {
                let col = data[(y * w + x) as usize + i] | 0xff000000;
                *p = mix(*p, col, coverage(x + i as i32, y, w, h, radius));
            }
        });
    }
    pub(super) unsafe fn fade(&self, r: RECT, base: u32, f: f64) {
        if f >= 1. {
            return;
        }
        let k = (f.clamp(0., 1.) * 255.).round() as u32;
        let bg = paint_color(base);
        self.pixels(self.scaled(r), |_, _, line| {
            for p in line {
                if *p != bg {
                    *p = mix(bg, *p, k)
                }
            }
        });
    }
}
#[test]
fn edge_coverage() {
    assert!(coverage(1, 1, 28, 28, 5.) < 255);
    assert_eq!(coverage(0, 0, 28, 28, 5.), 0);
    assert_eq!(coverage(12, 0, 28, 28, 5.), 255);
    assert_eq!(mix(0, 0xffffffff, 128), 0x80808080);
}
