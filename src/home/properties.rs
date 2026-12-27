use super::*;
use std::fs::Metadata;
use std::os::windows::fs::MetadataExt;
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

struct Sheet {
    window: HWND,
    path: PathBuf,
    tab: usize,
    hover: i32,
    buttons: Vec<(RECT, i32)>,
    file: Option<Metadata>,
    detail: Option<engine::Info>,
    pending: bool,
    rx: Receiver<Fact>,
}
enum Fact {
    File(Option<Metadata>),
    Detail(Option<engine::Info>),
}
thread_local! {static SHEET:RefCell<Option<Sheet>>=const{RefCell::new(None)};}
fn date(t: u64) -> String {
    let ft = FILETIME {
        dwLowDateTime: t as u32,
        dwHighDateTime: (t >> 32) as u32,
    };
    unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut local = utc;
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0
        {
            return "—".into();
        }
        format!(
            "{:02}/{:02}/{}    {:02}:{:02}:{:02}",
            local.wDay, local.wMonth, local.wYear, local.wHour, local.wMinute, local.wSecond
        )
    }
}
fn bytes(n: u64) -> String {
    let mut size = n as f64;
    let mut i = 0;
    while size >= 1024. && i < 4 {
        i += 1;
        size /= 1024.;
    }
    if i == 0 {
        format!("{n} bytes")
    } else {
        format!(
            "{:.2} {}   ({} bytes)",
            size,
            ["B", "KB", "MB", "GB", "TB"][i],
            n
        )
    }
}
impl Sheet {
    fn rows(&self) -> Vec<(&'static str, String)> {
        let mut rows = Vec::new();
        if self.tab == 0 {
            let ext = self
                .path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_uppercase();
            rows.push((
                "Tipo",
                format!("{}   ·   {}", tr(NAMES[kind(&self.path)]), ext),
            ));
            rows.push((
                "Ubicación",
                self.path
                    .parent()
                    .unwrap_or(Path::new(""))
                    .display()
                    .to_string(),
            ));
            if let Some(f) = &self.file {
                rows.push(("Tamaño", bytes(f.len())));
                rows.push(("Creado", date(f.creation_time())));
                rows.push(("Modificado", date(f.last_write_time())));
                rows.push(("Último acceso", date(f.last_access_time())));
                let mut attrs = vec![];
                if f.file_attributes() & 1 != 0 {
                    attrs.push(tr("Solo lectura"));
                }
                if f.file_attributes() & 2 != 0 {
                    attrs.push(tr("Oculto"));
                }
                if attrs.is_empty() {
                    attrs.push(tr("Normal"));
                }
                rows.push(("Atributos", attrs.join(" · ")));
            }
        } else if let Some(i) = &self.detail {
            for (name, v) in [
                ("Título", &i.title),
                ("Artista", &i.artist),
                ("Álbum", &i.album),
                ("Año", &i.date),
                ("Género", &i.genre),
                ("Pista", &i.track),
            ] {
                if !v.is_empty() {
                    rows.push((name, v.clone()))
                }
            }
            if i.dims.0 > 0 {
                rows.push(("Resolución", format!("{} × {} px", i.dims.0, i.dims.1)));
            }
            if kind(&self.path) != 3 && i.duration > 0. {
                rows.push(("Duración", viewer::time(i.duration)));
            }
            if kind(&self.path) == 1 && i.fps > 0. {
                rows.push(("Fotogramas", format!("{:.2} fps", i.fps)));
            }
            if !i.video.is_empty() {
                rows.push(("Formato", i.video.clone()))
            }
            if !i.technical.is_empty() {
                rows.push(("Audio", i.technical.clone()))
            }
        }
        rows
    }
    unsafe fn paint(&mut self, c: &Canvas, w: i32, h: i32) {
        self.buttons.clear();
        c.fill(rect(0, 0, w + 2, h + 2), 0x212225, 0);
        c.fill(rect(20, 17, 50, 50), 0x323336, 20);
        c.icon(20, 17, 50, 50, ICONS[kind(&self.path)], 24, ORANGE);
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        c.label(rect(84, 14, w - 104, 31), &name, 19, WHITE, true, false);
        c.label(
            rect(84, 44, w - 104, 23),
            "RustyMedia",
            13,
            MUTED,
            false,
            false,
        );
        c.fill(rect(20, 117, w - 40, 1), 0x37383d, 0);
        for (i, title) in ["General", "Detalles"].iter().enumerate() {
            let r = rect(20 + i as i32 * 118, 78, 112, 36);
            if self.hover == i as i32 {
                c.fill(r, 0x323336, 12);
            }
            c.label(r, tr(title), 14, WHITE, self.tab == i, true);
            if self.tab == i {
                c.fill(rect(r.left + 22, 116, 68, 3), ORANGE, 3);
            }
            self.buttons.push((r, i as i32));
        }
        let rows = self.rows();
        let rh = ((h - 213) / (rows.len() as i32).max(1)).clamp(20, 43);
        if rows.is_empty() {
            c.label(
                rect(20, 170, w - 40, 40),
                tr(if self.pending {
                    "Leyendo detalles…"
                } else {
                    "Sin metadatos adicionales"
                }),
                15,
                MUTED,
                false,
                true,
            );
        } else {
            c.fill(
                rect(20, 135, w - 40, rh * rows.len() as i32 + 8),
                0x292b30,
                18,
            );
            for (i, (label, value)) in rows.iter().enumerate() {
                let y = 139 + i as i32 * rh;
                c.label(rect(36, y, 127, rh), tr(label), 13, MUTED, false, false);
                c.label(rect(165, y, w - 200, rh), value, 14, WHITE, false, false);
                if i + 1 < rows.len() {
                    c.fill(rect(36, y + rh - 1, w - 72, 1), 0x37383d, 0);
                }
            }
        }
        for (id, r, label) in [
            (2, rect(20, h - 54, 215, 36), "Más opciones de Windows"),
            (3, rect(w - 242, h - 54, 114, 36), "Copiar ruta"),
            (4, rect(w - 118, h - 54, 98, 36), "Cerrar"),
        ] {
            let hot = id == self.hover;
            c.fill(
                r,
                if id == 4 {
                    if hot {
                        0xffb578
                    } else {
                        ORANGE
                    }
                } else if hot {
                    0x393a40
                } else {
                    0x292b30
                },
                12,
            );
            c.label(
                r,
                tr(label),
                13,
                if id == 4 { 0x231a12 } else { WHITE },
                id == 4,
                true,
            );
            self.buttons.push((r, id));
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            apply_theme(hwnd);
            SetTimer(hwnd, 1, 80, None);
        }
        WM_DPICHANGED => resize_dpi(hwnd, lp),
        WM_THEMECHANGED | WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => apply_theme(hwnd),
        WM_ERASEBKGND => return 1,
        WM_TIMER => SHEET.with_borrow_mut(|opt| {
            if let Some(s) = opt {
                while let Ok(ev) = s.rx.try_recv() {
                    match ev {
                        Fact::File(f) => s.file = f,
                        Fact::Detail(d) => {
                            s.detail = d;
                            s.pending = false;
                            KillTimer(hwnd, 1);
                        }
                    }
                    refresh(hwnd)
                }
            }
        }),
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut r = rect(0, 0, 0, 0);
            GetClientRect(hwnd, &mut r);
            if let Some(b) = canvas::Buffer::new(r.right, r.bottom) {
                let d = GetDpiForWindow(hwnd);
                SHEET.with_borrow_mut(|s| {
                    if let Some(s) = s {
                        s.paint(&Canvas(b.dc, d), dip(r.right, d), dip(r.bottom, d))
                    }
                });
                BitBlt(dc, 0, 0, r.right, r.bottom, b.dc, 0, 0, SRCCOPY);
            }
            EndPaint(hwnd, &ps);
        }
        WM_MOUSEMOVE | WM_LBUTTONUP => {
            let d = GetDpiForWindow(hwnd);
            let x = dip(lp as i16 as i32, d);
            let y = dip((lp >> 16) as i16 as i32, d);
            let mut action = None;
            SHEET.with_borrow_mut(|s| {
                if let Some(s) = s {
                    let id = s
                        .buttons
                        .iter()
                        .find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                        .map_or(-1, |a| a.1);
                    if s.hover != id {
                        s.hover = id;
                        refresh(hwnd);
                    }
                    if msg == WM_LBUTTONUP && id >= 0 {
                        if id < 2 {
                            s.tab = id as usize;
                            refresh(hwnd);
                        } else {
                            action = Some((id, s.path.clone()));
                        }
                    }
                }
            });
            if let Some((id, p)) = action {
                match id {
                    2 => {
                        SHObjectProperties(
                            hwnd,
                            SHOP_FILEPATH as u32,
                            wide(&p.to_string_lossy()).as_ptr(),
                            null(),
                        );
                    }
                    3 => menu::file_action(hwnd, &p, menu::PATH),
                    _ => {
                        DestroyWindow(hwnd);
                    }
                }
            }
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE || wp as u16 == VK_RETURN => {
            DestroyWindow(hwnd);
        }
        WM_KEYDOWN if matches!(wp as u16, VK_LEFT | VK_RIGHT | VK_TAB) => {
            SHEET.with_borrow_mut(|s| {
                if let Some(s) = s {
                    s.tab = 1 - s.tab;
                }
            });
            refresh(hwnd);
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            SHEET.with_borrow_mut(|s| {
                s.take();
            });
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
pub(super) unsafe fn show(owner: HWND, path: &Path) -> bool {
    let old = SHEET.with_borrow(|s| s.as_ref().map(|s| s.window));
    if let Some(w) = old {
        DestroyWindow(w);
    }
    let inst = GetModuleHandleW(null());
    let class = wide("RustyMediaInfo");
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.hInstance = inst;
    wc.lpfnWndProc = Some(proc);
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hIcon = LoadIconW(inst, 1 as *const u16);
    RegisterClassW(&wc);
    let mut area: MONITORINFO = std::mem::zeroed();
    area.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(
        MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
        &mut area,
    );
    let r = area.rcWork;
    let d = GetDpiForWindow(owner);
    let w = px(590, d).min(r.right - r.left);
    let h = px(580, d).min(r.bottom - r.top);
    let title = wide(&format!(
        "{} · {}",
        tr("Propiedades"),
        path.file_name().unwrap_or_default().to_string_lossy()
    ));
    let hwnd = CreateWindowExW(
        0,
        class.as_ptr(),
        title.as_ptr(),
        WS_CAPTION | WS_SYSMENU,
        (r.left + r.right - w) / 2,
        (r.top + r.bottom - h) / 2,
        w,
        h,
        owner,
        null_mut(),
        inst,
        null(),
    );
    if hwnd.is_null() {
        return false;
    }
    let (tx, rx) = mpsc::channel();
    let path = path.to_owned();
    SHEET.with_borrow_mut(|s| {
        *s = Some(Sheet {
            window: hwnd,
            path: path.clone(),
            tab: 0,
            hover: -1,
            buttons: vec![],
            file: None,
            detail: None,
            pending: true,
            rx,
        })
    });
    std::thread::spawn(move || {
        if tx.send(Fact::File(path.metadata().ok())).is_ok() {
            let _ = tx.send(Fact::Detail(engine::inspect(&path)));
        }
    });
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    true
}
