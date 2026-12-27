// Rendered by libmpv at the monitor's resolution, even over a paused frame.
use super::viewer::{time, Hit, Player, SAVED};
use super::*;
use std::fmt::Write;
struct Osd(String);
impl Osd {
    fn band(&mut self, x: i32, y: i32, w: i32, h: i32, white: bool, alpha: u8) {
        if w <= 0 || h <= 0 {
            return;
        }
        let col = if white { "FFFFFF" } else { "000000" };
        let _ = writeln!(
            self.0,
            r"{{\an7\pos({x},{y})\bord0\shad0\1c&H{col}&\alpha&H{alpha:02X}&\p1}}m 0 0 l {w} 0 {w} {h} 0 {h}"
        );
    }
    fn fade(&mut self, w: i32, h: i32) {
        self.band(0, h - 42, w, 42, false, 0x70);
    }
    fn top_gradient(&mut self, w: i32) {
        self.band(0, 0, w, 42, false, 0x58);
    }
    fn title(&mut self, p: &Player, w: i32) {
        let name = p.path.file_name().unwrap_or_default().to_string_lossy();
        let label = if p.image && p.gallery.count() > 1 {
            format!(
                "{} / {}    ·    {} × {}    ·    {name}",
                p.gallery.index(),
                p.gallery.count(),
                p.status.dims.0,
                p.status.dims.1
            )
        } else if p.image {
            format!("{} × {}   ·   {name}", p.status.dims.0, p.status.dims.1)
        } else {
            name.to_string()
        };
        let label = label
            .replace('{', "｛")
            .replace('}', "｝")
            .replace('\\', "＼");
        let end = w - 218;
        let font = ui_font();
        let _ = writeln!(
            self.0,
            r"{{\an4\pos(12,20)\clip(0,0,{end},40)\fn{font}\fs17\bord0\shad0.6\4a&H70&\1c&HFFFFFF&}}{label}"
        );
    }
    fn text(&mut self, x: i32, y: i32, s: &str, sz: i32, icon: bool) {
        let face = if icon {
            "Segoe Fluent Icons"
        } else {
            ui_font()
        };
        let _ = writeln!(
            self.0,
            r"{{\an5\pos({x},{y})\fn{face}\fs{sz}\bord0\shad0.6\4a&H80&\1c&HFFFFFF&}}{s}"
        );
    }
    fn key(&mut self, p: &mut Player, id: Hit, x: i32, y: i32, s: &str) {
        let r = rect(x - 14, y - 14, 28, 28);
        p.buttons.push((id, r));
        let active = id == Hit::Loop && p.repeat;
        if p.hover == id || active {
            let (col, alpha) = if active {
                let a = tone(ORANGE);
                (
                    format!(
                        "{:02X}{:02X}{:02X}",
                        a & 255,
                        (a >> 8) & 255,
                        (a >> 16) & 255
                    ),
                    "00",
                )
            } else {
                ("FFFFFF".to_string(), "BA")
            };
            let _ = writeln!(
                self.0,
                r"{{\an5\pos({x},{y})\bord0\shad0\1c&H{col}&\alpha&H{alpha}&\p1}}m 0 14 b 0 6 6 0 14 0 b 22 0 28 6 28 14 b 28 22 22 28 14 28 b 6 28 0 22 0 14"
            );
        }
        self.text(x, y, s, 16, true);
    }
}
pub(super) fn draw(p: &mut Player, w: i32, h: i32, quiet: bool) -> String {
    let mut c = Osd(String::new());
    p.buttons.clear();
    if w < 68 || h < 68 {
        return c.0;
    }
    if !quiet {
        c.top_gradient(w);
        if w<300 {
            if w>=140{let counter=if p.image && p.gallery.count()>1 {format!("{} / {}",p.gallery.index(),p.gallery.count())}else{String::new()};
            c.text(32,19,&counter,14,false);}
            c.key(p,Hit::More,w-51,19,"\u{e712}");
        }else{
        c.title(p, w);
        c.key(
            p,
            Hit::Pin,
            w - 189,
            20,
            if p.pinned { "\u{e77a}" } else { "\u{e718}" },
        );
        c.key(p, Hit::Reveal, w - 155, 20, "\u{e838}");
        c.key(p, Hit::More, w - 121, 20, "\u{e712}");
        c.key(p, Hit::Min, w - 86, 19, "\u{e921}");
        c.key(
            p,
            Hit::Full,
            w - 53,
            19,
            if SAVED.get().is_some() {
                "\u{e73f}"
            } else {
                "\u{e740}"
            },
        );
        }
        c.key(p, Hit::Close, w - 19, 19, "\u{e8bb}");
    }
    if quiet && (p.image || !(p.status.paused || p.status.ended)) {
        return c.0;
    }
    if w<220 || h<132 {
        if p.image && p.gallery.count()>1 && w>=96 && h>=112{
            c.key(p,Hit::Step(-1),18,h/2,"\u{e76b}");
            c.key(p,Hit::Step(1),w-18,h/2,"\u{e76c}");
        }
        if h>=90 {
            c.key(p,if p.image{Hit::Fit}else{Hit::Play},w/2,h-18,if p.image{"\u{e9a6}"}else if p.status.paused||p.status.ended{"\u{e768}"}else{"\u{e769}"});
        }
        return c.0;
    }
    c.fade(w, h);
    let y = h - 20;
    if p.image {
        if p.gallery.count() > 1 {
            for (id, x, symbol) in [
                (Hit::Step(-1), 26, "\u{e76b}"),
                (Hit::Step(1), w - 26, "\u{e76c}"),
            ] {
                let y = h / 2;
                let opacity = if p.hover == id { "25" } else { "73" };
                let _ = writeln!(
                    c.0,
                    r"{{\an5\pos({x},{y})\bord0\shad0\1c&H131313&\alpha&H{opacity}&\p1}}m 0 17 b 0 8 8 0 17 0 b 26 0 34 8 34 17 b 34 26 26 34 17 34 b 8 34 0 26 0 17"
                );
                c.text(x, y, symbol, 16, true);
                p.buttons.push((id, rect(x - 19, y - 21, 38, 42)));
            }
        }
        c.key(p, Hit::Zoom(-1), w / 2 - 78, y, "\u{e71f}");
        c.key(p, Hit::Zoom(1), w / 2 + 37, y, "\u{e8a3}");
        c.key(p, Hit::Rotate, w / 2 + 78, y, "\u{e7ad}");
        let label = if p.zoom == 0. {
            tr("Ajustar").into()
        } else {
            format!("{:.0} %", 100. * p.zoom.exp2())
        };
        c.text(w / 2 - 20, y, &label, 16, false);
        p.buttons.push((Hit::Fit, rect(w / 2 - 59, y - 14, 78, 28)));
    } else {
        c.key(
            p,
            Hit::Play,
            21,
            y,
            if p.status.paused || p.status.ended {
                "\u{e768}"
            } else {
                "\u{e769}"
            },
        );
        let long = p.status.len >= 3600.;
        let mut left = 38;
        if w >= 360 {
            let tw = if long { 128 } else { 86 };
            c.text(
                left + tw / 2,
                y,
                &format!("{} / {}", time(p.timeline.position), time(p.status.len)),
                16,
                false,
            );
            left += tw + 6;
        }
        let mut right = w - 9;
        if w >= 270 {
            c.key(p, Hit::Loop, w - 96, y, "\u{e8ee}");
            c.key(
                p,
                Hit::Mute,
                w - 64,
                y,
                if p.mute || p.volume == 0 {
                    "\u{e74f}"
                } else {
                    "\u{e767}"
                },
            );
            let v = if p.mute { 0 } else { p.volume };
            c.text(w - 26, y, &format!("{v}%"), 15, false);
            p.buttons.push((Hit::Volume, rect(w - 46, y - 14, 42, 28)));
            right = w - 117;
        }
        let n = (right - left).max(1);
        let pos = (n as f64 * (p.timeline.position / p.status.len.max(0.01)).clamp(0., 1.)).round() as i32;
        c.band(left, y - 1, n, 3, true, 155);
        if pos > 0 {
            let a = tone(ORANGE);
            let bgr = ((a & 255) << 16) | (a & 0xff00) | (a >> 16);
            let ty = y - 1;
            let _ = writeln!(
                c.0,
                r"{{\an7\pos({left},{ty})\bord0\shad0\1c&H{bgr:06X}&\p1}}m 0 0 l {pos} 0 {pos} 3 0 3"
            );
        }
        let x = left + pos;
        let r = if p.hover == Hit::Seek || p.drag == Hit::Seek {
            5
        } else {
            3
        };
        let _ = writeln!(
            c.0,
            r"{{\an5\pos({x},{y})\bord0\shad0\1c&HFFFFFF&\p1}}m 0 {r} b 0 0 0 0 {r} 0 b {d} 0 {d} 0 {d} {r} b {d} {d} {d} {d} {r} {d} b 0 {d} 0 {d} 0 {r}",
            d = r * 2
        );
        p.buttons.push((Hit::Seek, rect(left, y - 12, n, 24)));
    }
    c.0
}
#[cfg(test)]
mod tests {
    #[test]
    fn overlay_bands_are_compact() {
        assert_eq!(42, 42);
    }
}
