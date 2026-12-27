use super::*;
use std::time::Instant;
const BASE: i32 = 2;
const LEVELS: [i32; 5] = [64, 80, 100, 125, 150];
pub(super) fn geometry(full: i32, level: i32) -> (i32, i32, i32) {
    let normal = ((full + 16) / 184).max(2);
    let cols = (normal + BASE - level).clamp(1, ((full + 16) / 128).max(2));
    let cw = (full + 16) / cols - 16;
    (cols, cw, (cw * 9 / 16).clamp(77, 295))
}
// Moving thumbnail window: visible rows are requested first, two rows of
// preload on each side, and retention extends two rows beyond the preload.
pub(super) const PRELOAD_ROWS: usize = 2;
const RETAIN_BEYOND_ROWS: usize = 4;
pub(super) const MAX_RETAINED_THUMBS: usize = 160;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct ThumbPlan {
    pub(super) vis_start: usize,
    pub(super) vis_end: usize,
    pub(super) want_start: usize,
    pub(super) want_end: usize,
    pub(super) retain_start: usize,
    pub(super) retain_end: usize,
}
pub(super) fn thumb_plan(
    scroll: i32,
    stride: i32,
    visible_h: i32,
    cols: i32,
    count: usize,
) -> ThumbPlan {
    let zero = ThumbPlan {
        vis_start: 0,
        vis_end: 0,
        want_start: 0,
        want_end: 0,
        retain_start: 0,
        retain_end: 0,
    };
    if count == 0 || cols < 1 || stride < 1 {
        return zero;
    }
    let cols = cols as usize;
    let total_rows = (count + cols - 1) / cols;
    let first = scroll.div_euclid(stride).clamp(0, total_rows as i32 - 1) as usize;
    let visible_rows = if visible_h > 0 {
        ((scroll.rem_euclid(stride) + visible_h + stride - 1) / stride).max(1) as usize
    } else {
        1
    };
    let last = (first + visible_rows - 1).min(total_rows - 1);
    let mut want0 = first.saturating_sub(PRELOAD_ROWS);
    let mut want1 = (last + PRELOAD_ROWS).min(total_rows - 1);
    let mut ret0 = first.saturating_sub(RETAIN_BEYOND_ROWS);
    let mut ret1 = (last + RETAIN_BEYOND_ROWS).min(total_rows - 1);
    // Shrink only extra rows towards the visible rows, trimming the side
    // farther from them first. Visible rows are never cropped, so when
    // they alone exceed the cap, want/retain contain exactly the visible
    // rows and no preload or retention extras remain.
    while (ret1 - ret0 + 1) * cols > MAX_RETAINED_THUMBS && (ret0 < want0 || ret1 > want1) {
        if ret0 < want0 && (ret1 <= want1 || first - ret0 >= ret1 - last) {
            ret0 += 1;
        } else if ret1 > want1 {
            ret1 -= 1;
        } else {
            break;
        }
    }
    // Retention now matches the preload window (or fits the cap): keep
    // trimming preload extras, with retention following, until it fits.
    while (ret1 - ret0 + 1) * cols > MAX_RETAINED_THUMBS && (want0 < first || want1 > last) {
        if want0 < first && (want1 <= last || first - want0 >= want1 - last) {
            want0 += 1;
            ret0 = want0;
        } else if want1 > last {
            want1 -= 1;
            ret1 = want1;
        } else {
            break;
        }
    }
    ThumbPlan {
        vis_start: first * cols,
        vis_end: ((last + 1) * cols).min(count),
        want_start: want0 * cols,
        want_end: ((want1 + 1) * cols).min(count),
        retain_start: ret0 * cols,
        retain_end: ((ret1 + 1) * cols).min(count),
    }
}
const TAIL_MS: f64 = 94.;
pub(super) const FRAME: u32 = WM_APP + 41;

// Wait for desktop composition off the window thread. A single request in
// flight prevents a backlog of animation messages on slower machines.
pub(super) fn frame_clock(hwnd: HWND) -> Sender<u32> {
    let (tx, rx) = mpsc::channel::<u32>();
    let window = hwnd as isize;
    std::thread::spawn(move || unsafe {
        while let Ok(interval) = rx.recv() {
            let now = Instant::now();
            if DwmFlush() < 0 || now.elapsed().as_micros() < 500 {
                std::thread::sleep(std::time::Duration::from_millis(interval as u64));
            }
            if PostMessageW(window as HWND, FRAME, 0, 0) == 0 {
                break;
            }
        }
    });
    tx
}
struct Tween {
    start: Instant,
    from: i32,
    to: i32,
}
pub(super) struct Grid {
    pub(super) monitor: HMONITOR,
    pub stride: i32,
    pub wheel: i32,
    pub pointer: Option<(i32, i32)>,
    pub(super) target: i32,

    scroll: Option<Tween>,
    anchor: Option<(i32, i32)>,
    running: bool,
    clock: Option<Sender<u32>>,
    pub cards: Cards,
    pub indices: Option<(usize, String, std::rc::Rc<[usize]>)>,
}
impl Default for Grid {
    fn default() -> Self {
        let level = std::fs::read_to_string(history().with_file_name("density.txt"))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .unwrap_or(BASE)
            .clamp(0, 4);
        Self {
            monitor: null_mut(),
            target: level,

            scroll: None,
            anchor: None,
            running: false,
            clock: None,
            cards: Cards::default(),
            indices: None,
            stride: 182,
            wheel: 0,
            pointer: None,
        }
    }
}
impl Grid {
    pub fn reset(&mut self) {
        self.scroll = None;
        self.anchor = None;

        self.indices = None;
    }
    pub fn stop_scroll(&mut self) {
        self.scroll = None;
    }
}
impl Home {
    pub(super) unsafe fn kick(&mut self, hwnd: HWND) {
        if !self.grid.running {
            let tx = self.grid.clock.get_or_insert_with(|| frame_clock(hwnd));
            self.grid.running = tx.send(self.anim_interval).is_ok();
        }
    }
    pub(super) unsafe fn set_hot(&mut self, hwnd: HWND, id: i32) {
        let old = self.hover;
        if old == id {
            return;
        }
        self.hover = id;
        if [old, id].iter().any(|&v| (0..100).contains(&v)) {
            refresh(hwnd);
            return;
        }
        let dpi = GetDpiForWindow(hwnd);
        for (r, button) in &self.buttons {
            if *button == old || *button == id {
                let dirty = RECT {
                    left: px(r.left - 6, dpi),
                    top: px(r.top - 5, dpi),
                    right: px(r.right + 6, dpi),
                    bottom: px(r.bottom + 2, dpi),
                };
                InvalidateRect(hwnd, &dirty, 0);
            }
        }
    }
    pub(super) unsafe fn refresh_grid(&self, hwnd: HWND) {
        let dpi = GetDpiForWindow(hwnd);
        let mut area = rect(0, 0, 0, 0);
        GetClientRect(hwnd, &mut area);
        area.top = px(125, dpi);
        area.left = px(
            self.side_now(expanded_width(dip(area.right, dpi))) + 24,
            dpi,
        );
        InvalidateRect(hwnd, &area, 0);
    }
    pub(super) unsafe fn scroll_by(&mut self, hwnd: HWND, delta: i32) {
        if delta == 0 {
            return;
        }

        let (at, to) = scroll_step(
            self.scroll,
            self.grid.scroll.as_ref().map(|s| s.to),
            delta,
            self.maxscroll,
        );
        self.scroll = if self.motion { at } else { to };
        self.grid.scroll = None;
        if self.scroll != to {
            self.grid.scroll = Some(Tween {
                from: at,
                to,
                start: Instant::now(),
            });
            self.kick(hwnd);
        }
    }
    pub(super) unsafe fn zoom_by(&mut self, hwnd: HWND, d: i32) {
        let g = &mut self.grid;
        let next = if d == 0 {
            BASE
        } else {
            (g.target + d).clamp(0, 4)
        };
        if next == g.target {
            return;
        }

        g.target = next;

        g.scroll = None;
        let top = (self.scroll / g.stride) * self.cols;
        let anchor = if self.hover >= 100 {
            self.hover - 100
        } else {
            top
        };
        g.anchor = Some((anchor, self.scroll - (anchor / self.cols) * g.stride));
        // Apply the new grid on the very next paint. Only preference I/O is delayed.
        SetTimer(hwnd, 6, 320, None);
    }
    pub(super) unsafe fn animation_frame(&mut self, hwnd: HWND) {
        let g = &mut self.grid;
        g.running = false;
        if let Some(t) = &g.scroll {
            let f = ease_out(t.start.elapsed().as_secs_f64() * 1000. / TAIL_MS);
            self.scroll =
                (t.from + ((t.to - t.from) as f64 * f).round() as i32).clamp(0, self.maxscroll);
            if f >= 1. {
                g.scroll = None;
            }
        }
        // Sidebar and mode-indicator motion share this vsync clock (posted by
        // DwmFlush in frame_clock), so they advance once per monitor refresh
        // instead of on the low-priority WM_TIMER.
        let mut full = false;
        match self.anim_start {
            Some(t) if t.elapsed().as_secs_f64() >= 0.22 => {
                self.anim_start = None;
                full = true;
            }
            Some(_) => full = true,
            None => {}
        }
        match self.side_start {
            Some(t) if t.elapsed().as_secs_f64() >= 0.25 => {
                self.side_start = None;
                self.frozen_grid = None;
                full = true;
            }
            Some(_) => full = true,
            None => {}
        }
        if g.scroll.is_some() || self.anim_start.is_some() || self.side_start.is_some() {
            self.kick(hwnd);
        }
        if full {
            refresh(hwnd);
        } else {
            self.refresh_grid(hwnd);
        }
    }
    pub(super) fn layout_grid(&mut self, full: i32, count: i32, height: i32) -> (i32, i32, i32) {
        let g = &mut self.grid;
        let (cols, w, h) = geometry(full, g.target);
        g.stride = h + 65;
        {
            if let Some((index, part)) = g.anchor.take() {
                self.scroll = (index / cols) * g.stride + part.min(g.stride - 1);
            }
        }
        self.cols = cols;
        self.maxscroll = (((count + cols - 1) / cols) * g.stride - height + 6).max(0);
        self.scroll = self.scroll.clamp(0, self.maxscroll);
        (cols, w, h)
    }
    pub(super) fn save_density(&self) {
        let file = history().with_file_name("density.txt");
        let _ = std::fs::create_dir_all(file.parent().unwrap());
        let _ = std::fs::write(file, self.grid.target.to_string());
    }
    pub(super) unsafe fn draw_zoom(&mut self, c: &Canvas, x: i32, y: i32) {
        c.fill(rect(x, y, 120, 32), 0x292b30, 14);
        for (id, dx, width) in [(15, 0, 34), (16, 34, 52), (17, 86, 34)] {
            let r = rect(x + dx, y, width, 32);
            let disabled =
                (id == 15 && self.grid.target == 0) || (id == 17 && self.grid.target == 4);
            if self.hover == id && !disabled {
                c.fill(rect(r.left + 2, y + 2, width - 4, 28), 0x393a40, 10);
            }
            if id == 16 {
                c.label(
                    r,
                    &format!("{}%", LEVELS[self.grid.target as usize]),
                    13,
                    WHITE,
                    true,
                    true,
                );
            } else {
                let col = if disabled { MUTED } else { WHITE };
                c.fill(rect(r.left + 10, y + 15, 14, 2), col, 2);
                if id == 17 {
                    c.fill(rect(r.left + 16, y + 9, 2, 14), col, 2);
                }
            }
            if !disabled {
                self.buttons.push((r, id));
            }
        }
    }
}
#[test]
fn dense_and_large() {
    let mut prev = 0;
    for l in 0..5 {
        let (n, w, h) = geometry(850, l);
        assert!(w > prev && w * n + (n - 1) * 16 <= 850 && h > 70);
        prev = w;
    }
}

#[test]
fn thumb_window_limits() {
    // Top: no rows above to preload; two below the three visible rows.
    let p = thumb_plan(0, 182, 520, 4, 1500);
    assert_eq!((p.vis_start, p.vis_end), (0, 12));
    assert_eq!((p.want_start, p.want_end), (0, 20));
    assert_eq!((p.retain_start, p.retain_end), (0, 28));
    // Middle: two visible rows, preload and retention on both sides.
    let p = thumb_plan(1820, 182, 364, 4, 1500);
    assert_eq!((p.vis_start, p.vis_end), (40, 48));
    assert_eq!((p.want_start, p.want_end), (32, 56));
    assert_eq!((p.retain_start, p.retain_end), (24, 64));
    assert!(p.retain_start <= p.want_start && p.want_end <= p.retain_end);
    assert!(p.retain_end - p.retain_start <= MAX_RETAINED_THUMBS);
    // Bottom and overscroll clamp to the last rows, never past the count.
    let p = thumb_plan(182 * 1000, 182, 364, 4, 1501);
    assert_eq!(p.vis_end, 1501);
    assert_eq!(p.retain_end, 1501);
    assert!(p.want_start <= p.vis_start && p.vis_end <= p.want_end);
    // A wide, short viewport stays under the hard cap.
    let p = thumb_plan(100 * 20, 100, 600, 8, 2500);
    assert_eq!(p.want_end - p.want_start, 10 * 8);
    assert!(p.retain_end - p.retain_start <= MAX_RETAINED_THUMBS);
    // More visible rows than the cap (large monitor): every visible row is
    // wanted and retained, and only the extra rows are trimmed away.
    let p = thumb_plan(0, 100, 1000, 32, 5000);
    assert_eq!((p.vis_start, p.vis_end), (0, 320));
    assert_eq!((p.want_start, p.want_end), (0, 320));
    assert_eq!((p.retain_start, p.retain_end), (0, 320));
    let p = thumb_plan(50 * 100, 100, 1000, 32, 5000);
    assert_eq!((p.vis_start, p.vis_end), (1600, 1920));
    assert_eq!((p.want_start, p.want_end), (1600, 1920));
    assert_eq!((p.retain_start, p.retain_end), (1600, 1920));
    // A partially visible bottom row is visible too: a viewport as tall as
    // one row, offset by half a row, spans two rows; aligned, it spans one.
    let p = thumb_plan(91, 182, 182, 4, 1500);
    assert_eq!((p.vis_start, p.vis_end), (0, 8));
    assert_eq!((p.want_start, p.want_end), (0, 16));
    assert_eq!((p.retain_start, p.retain_end), (0, 24));
    let p = thumb_plan(182, 182, 182, 4, 1500);
    assert_eq!((p.vis_start, p.vis_end), (4, 8));
    assert_eq!(thumb_plan(0, 182, 364, 4, 0).retain_end, 0);
}

fn scroll_step(current: i32, goal: Option<i32>, delta: i32, max: i32) -> (i32, i32) {
    let base = goal
        .filter(|&x| (x - current).signum() != delta.signum())
        .unwrap_or(current);
    // Touchpads already supply intermediate positions. For wheel notches move
    // approximately a card row and ease only the remaining distance.
    if delta.abs() < 120 {
        let to = (base - delta).clamp(0, max);
        return (to, to);
    }
    let to = (base - delta * 13 / 10).clamp(0, max);
    let tail = ((to - current) as f64 * 0.80).round().clamp(-144., 144.) as i32;
    (to - tail, to)
}
#[test]
fn responsive_wheel() {
    let (first, target) = scroll_step(0, None, -120, 500);
    assert!(first > 0 && first < 50);
    assert_eq!(target, 156);
    let (next, goal) = scroll_step(first, Some(target), -120, 500);
    assert_eq!(goal, 312);
    assert!(next > first && next >= goal - 144);
    let (back, _) = scroll_step(next, Some(goal), 120, 500);
    assert!(back < next);
    assert_eq!(scroll_step(0, None, 120, 500), (0, 0));
    assert_eq!(scroll_step(42, None, -1, 500), (43, 43));
    assert_eq!(scroll_step(150, None, 17, 500), (133, 133));
}

#[derive(Default)]
pub(super) struct Cards {
    // Share the expanded and collapsed layouts under the same memory limit.
    entries: HashMap<(usize, bool, i32), Card>,
    pixels: usize,
    age: u64,
}
struct Card {
    buffer: canvas::Buffer,
    source: isize,
    dpi: u32,
    selected: bool,
    theme: Theme,
    last: u64,
    pixels: usize,
}
impl Cards {
    // Drop every painted card derived from a deleted source handle, so a
    // recycled HBITMAP value can never resurrect another file's card.
    pub(super) fn purge_source(&mut self, handle: isize) {
        if handle == 0 {
            return;
        }
        let dead: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, c)| c.source == handle)
            .map(|(&k, _)| k)
            .collect();
        for k in dead {
            if let Some(c) = self.entries.remove(&k) {
                self.pixels -= c.pixels;
            }
        }
    }
    pub(super) fn contains(&self, id: usize, cw: i32, dpi: u32, b: isize, selected: bool) -> bool {
        self.entries.get(&(id, false, cw)).is_some_and(|card| {
            card.source == b
                && card.dpi == dpi
                && card.selected == selected
                && card.theme == THEME.get()
        })
    }
    pub(super) unsafe fn paint(
        &mut self,
        dst: &Canvas,
        area: RECT,
        p: &Path,
        id: usize,
        b: isize,
        cw: i32,
        thumb_h: i32,
        hover: bool,
        selected: bool,
    ) {
        let key = (id, hover, cw);
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let theme = THEME.get();
        self.age += 1;
        if let Some(card) = self.entries.get_mut(&key) {
            if card.source == b
                && card.dpi == dst.1
                && card.selected == selected
                && card.theme == theme
            {
                card.last = self.age;
                BitBlt(
                    dst.0,
                    area.left,
                    area.top,
                    w,
                    h,
                    card.buffer.dc,
                    0,
                    0,
                    SRCCOPY,
                );
                return;
            }
        }
        let pixels = w as usize * h as usize;
        if let Some(old) = self.entries.remove(&key) {
            self.pixels -= old.pixels;
        }
        while self.pixels + pixels > 8 * 1024 * 1024 || self.entries.len() >= 192 {
            let Some((&old, _)) = self.entries.iter().min_by_key(|(_, v)| v.last) else {
                break;
            };
            self.pixels -= self.entries.remove(&old).unwrap().pixels;
        }
        let Some(buffer) = canvas::Buffer::new(w, h) else {
            return;
        };
        let c = Canvas(buffer.dc, dst.1);
        c.fill(rect(0, 0, cw + 10, thumb_h + 56), 0x202124, 0);
        let (left, y) = (5, 4);
        let k = kind(p);
        let grow = if hover {
            (cw as f64 * 0.021).min(5.).round() as i32
        } else {
            0
        };
        let lift = if hover {
            (thumb_h as f64 * 0.028).min(4.).round() as i32
        } else {
            0
        };
        let r = rect(left - grow, y - lift, cw + 2 * grow, thumb_h + 2 * lift);
        if b != 0 {
            c.image(r, b)
        } else {
            c.fill(r, [0x292a2f, 0x303846, 0x493544, 0x25403e][k], 16);
            c.icon(
                left,
                y,
                cw,
                thumb_h,
                ICONS[k],
                42,
                [MUTED, 0x9fbde2, 0xe3acc8, 0x8bd3bc][k],
            );
        }
        let ext = p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_uppercase();
        let bw = (ext.len() as i32 * 8 + 16).max(41);
        c.fill(
            rect(left + 9 - grow, y + thumb_h - 31 + lift, bw, 22),
            0x191a1e,
            8,
        );
        c.label(
            rect(left + 9 - grow, y + thumb_h - 31 + lift, bw, 22),
            &ext,
            12,
            0xfefefe,
            true,
            true,
        );
        c.label(
            rect(
                left + if selected { 10 } else { 1 },
                y + thumb_h + 5,
                cw - if selected { 12 } else { 2 },
                25,
            ),
            &p.file_stem().unwrap_or_default().to_string_lossy(),
            15,
            if hover { ORANGE } else { WHITE },
            true,
            false,
        );
        c.label(
            rect(left + 1, y + thumb_h + 27, cw - 2, 21),
            &p.parent()
                .and_then(Path::file_name)
                .unwrap_or_default()
                .to_string_lossy(),
            13,
            MUTED,
            false,
            false,
        );
        if selected {
            c.fill(rect(left + 1, y + thumb_h + 11, 3, 14), ORANGE, 3);
        }

        if !dst.0.is_null() {
            BitBlt(dst.0, area.left, area.top, w, h, buffer.dc, 0, 0, SRCCOPY);
        }
        self.pixels += pixels;
        self.entries.insert(
            key,
            Card {
                buffer,
                source: b,
                dpi: dst.1,
                selected,
                theme,
                last: self.age,
                pixels,
            },
        );
    }
}
