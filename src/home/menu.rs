use super::*;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};
pub const OPEN: i32 = 1;
pub const REVEAL: i32 = 2;
pub(super) const PATH: i32 = 3;
const NAME: i32 = 4;
const PROPERTIES: i32 = 5;
const MENU_FINISH: u32 = WM_APP + 100;
impl Item {
    fn icon(&self) -> &'static str {
        match self.id {
            40..=44 if self.id - 40 == lang::selected() as i32 => "\u{e73e}",
            OPEN => "\u{e8a7}",
            REVEAL => "\u{e838}",
            PATH => "\u{e71b}",
            NAME => "\u{e8c8}",
            PROPERTIES => "\u{e946}",
            10 => "\u{e9a6}",
            11 => "\u{e8a3}",
            12 => "\u{e71f}",
            13 => "\u{e7ad}",
            14 if self.label.starts_with("Pausar") => "\u{e769}",
            14 => "\u{e768}",
            15 if self.label.starts_with("Activar") => "\u{e767}",
            15 => "\u{e74f}",
            16 => "\u{e8ee}",
            17 if self.label.starts_with("Salir") => "\u{e73f}",
            17 => "\u{e740}",
            18 if self.label.starts_with("Dejar") => "\u{e77a}",
            18 => "\u{e718}",
            20 => "\u{e76b}",
            21 => "\u{e76c}",
            19 => "\u{e8e5}",
            _ => "",
        }
    }
}

#[derive(Clone)]
struct Item {
    id: i32,
    label: String,
    shortcut: String,
    sep: bool,
}
pub struct Menu {
    items: std::cell::RefCell<Vec<Item>>,
}
impl Menu {
    pub unsafe fn new() -> Self {
        Self {
            items: Default::default(),
        }
    }
    pub unsafe fn add(&self, id: i32, label: &str) {
        let (text, key) = match label.split_once('\t') {
            Some((a, b)) => (a, b),
            None => (label, ""),
        };
        self.items.borrow_mut().push(Item {
            id,
            label: text.to_owned(),
            shortcut: key.to_owned(),
            sep: false,
        });
    }
    pub unsafe fn sep(&self) {
        self.items.borrow_mut().push(Item {
            id: 0,
            label: String::new(),
            shortcut: String::new(),
            sep: true,
        });
    }
    pub unsafe fn files(&self) {
        self.add(REVEAL, "Abrir ubicación del archivo");
        self.add(PATH, "Copiar ruta");
        self.add(NAME, "Copiar nombre");
        self.sep();
        self.add(PROPERTIES, "Propiedades\tAlt+Intro");
    }
    pub unsafe fn run(&self, hwnd: HWND, pt: POINT) -> i32 {
        let dpi = GetDpiForWindow(hwnd);
        let font = menu_font(dpi);
        let dc = GetDC(hwnd);
        let items: Vec<Item> = self.items.borrow().clone();
        let mut rects: Vec<RECT> = Vec::new();
        let mut w_log = 0i32;
        let mut y_log = 6i32;
        for item in &items {
            let ih = if item.sep { 9 } else { 35 };
            if !item.sep {
                let mut iw = 44 + dip(text_w(dc, font, tr(&item.label)), dpi);
                if !item.shortcut.is_empty() {
                    iw += 18 + dip(text_w(dc, font, tr(&item.shortcut)), dpi) + 8;
                }
                w_log = w_log.max(iw + 16);
            }
            rects.push(RECT {
                left: 6,
                top: y_log,
                right: 0,
                bottom: y_log + ih,
            });
            y_log += ih;
        }
        ReleaseDC(hwnd, dc);
        DeleteObject(font);
        let w_log = w_log.max(248) + 12;
        let h_log = y_log + 6;
        for r in rects.iter_mut() {
            r.right = w_log - 6;
        }
        let (pw, ph) = (px(w_log, dpi), px(h_log, dpi));
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut minfo: MONITORINFO = std::mem::zeroed();
        minfo.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let work = if GetMonitorInfoW(mon, &mut minfo) != 0 {
            minfo.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: pw,
                bottom: ph,
            }
        };
        let mut x = pt.x;
        let mut y = pt.y;
        if x + pw > work.right {
            x = work.right - pw;
        }
        if y + ph > work.bottom {
            y = work.bottom - ph;
        }
        x = x.max(work.left);
        y = y.max(work.top);
        let class = wide("RustyMediaMenu");
        let inst = GetModuleHandleW(null_mut());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.style = CS_DROPSHADOW;
        wc.lpfnWndProc = Some(menu_proc);
        wc.hInstance = inst;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        POPUP.with(|p| {
            *p.borrow_mut() = Some(Popup {
                items,
                rects,
                hover: -1,
                chosen: 0,
                done: false,
                w: w_log,
                h: h_log,
            })
        });
        let menu_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP,
            x,
            y,
            pw.max(1),
            ph.max(1),
            hwnd,
            null_mut(),
            inst,
            null(),
        );
        if menu_hwnd.is_null() {
            POPUP.with(|p| *p.borrow_mut() = None);
            return 0;
        }
        let dark = THEME.get().dark as i32;
        DwmSetWindowAttribute(menu_hwnd, 20, (&dark as *const i32).cast(), 4);
        let corners = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            menu_hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corners as *const i32).cast(),
            4,
        );
        if THEME.get().glass {
            let mat = DWMSBT_TRANSIENTWINDOW;
            DwmSetWindowAttribute(
                menu_hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE as u32,
                &mat as *const _ as *const c_void,
                4,
            );
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            DwmExtendFrameIntoClientArea(menu_hwnd, &margins);
        }
        ShowWindow(menu_hwnd, SW_SHOW);
        SetActiveWindow(menu_hwnd);
        SetFocus(menu_hwnd);
        SetCapture(menu_hwnd);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            let done = POPUP.with(|p| p.borrow().as_ref().map_or(true, |s| s.done));
            if done {
                break;
            }
            let r = GetMessageW(&mut msg, null_mut(), 0, 0);
            if r <= 0 {
                PostQuitMessage(msg.wParam as i32);
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if GetCapture() == menu_hwnd {
            ReleaseCapture();
        }
        if IsWindow(menu_hwnd) != 0 {
            DestroyWindow(menu_hwnd);
        }
        let chosen = POPUP.with(|p| p.borrow().as_ref().map_or(0, |s| s.chosen));
        POPUP.with(|p| *p.borrow_mut() = None);
        chosen
    }
}
struct Popup {
    items: Vec<Item>,
    rects: Vec<RECT>,
    hover: i32,
    chosen: i32,
    done: bool,
    w: i32,
    h: i32,
}
thread_local! {
    static POPUP: std::cell::RefCell<Option<Popup>> = const { std::cell::RefCell::new(None) };
}
unsafe fn popup_finish(hwnd: HWND, chosen: i32) {
    POPUP.with(|p| {
        if let Some(s) = p.borrow_mut().as_mut() {
            s.chosen = chosen;
            s.done = true;
        }
    });
    if GetCapture() == hwnd {
        ReleaseCapture();
    }
    DestroyWindow(hwnd);
}
unsafe fn draw_popup(c: Canvas, s: &Popup) {
    c.fill(rect(0, 0, s.w + 1, s.h + 1), 0x191a1d, 0);
    let font = menu_font(c.1);
    for (i, item) in s.items.iter().enumerate() {
        let r = s.rects[i];
        let mid = (r.top + r.bottom) / 2;
        if item.sep {
            c.fill(
                rect(r.left + 10, mid, r.right - r.left - 20, 1),
                0x37383d,
                0,
            );
            continue;
        }
        let active = s.hover == i as i32;
        if active {
            c.fill(
                rect(r.left, r.top + 1, r.right - r.left, r.bottom - r.top - 2),
                0x393a40,
                12,
            );
        }
        c.icon(
            r.left + 6,
            r.top,
            26,
            r.bottom - r.top,
            item.icon(),
            16,
            if active || item.id == OPEN || (40..=44).contains(&item.id) {
                ORANGE
            } else {
                WHITE
            },
        );
        let sw = if item.shortcut.is_empty() {
            0
        } else {
            dip(text_w(c.0, font, tr(&item.shortcut)), c.1) + 12
        };
        let left = r.left + 40;
        let end = r.right - 10;
        c.label(
            rect(left, r.top, end - left - sw - 6, r.bottom - r.top),
            tr(&item.label),
            14,
            WHITE,
            false,
            false,
        );
        if sw > 0 {
            c.label(
                rect(end - sw, r.top, sw, r.bottom - r.top),
                tr(&item.shortcut),
                12,
                MUTED,
                false,
                true,
            );
        }
    }
    DeleteObject(font);
}
unsafe fn paint_menu(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let (w, h) = (rc.right, rc.bottom);
    if w > 0 && h > 0 {
        let mem = CreateCompatibleDC(dc);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biSizeImage = (w * h * 4) as u32;
        let mut pixels = null_mut();
        let bmp = CreateDIBSection(dc, &mut info, 0, &mut pixels, null_mut(), 0);
        if !bmp.is_null() {
            let old = SelectObject(mem, bmp);
            let dpi = GetDpiForWindow(hwnd);
            let c = Canvas(mem, dpi);
            POPUP.with(|p| {
                if let Some(s) = p.borrow().as_ref() {
                    draw_popup(c, s);
                }
            });
            BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
        }
        DeleteDC(mem);
    }
    EndPaint(hwnd, &mut ps);
}
unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS => {
            PostMessageW(hwnd, MENU_FINISH, 0, 0);
            0
        }
        WM_PAINT => {
            paint_menu(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let dpi = GetDpiForWindow(hwnd);
            let (x, y) = (
                dip(lp as i16 as i32, dpi),
                dip((lp >> 16) as i16 as i32, dpi),
            );
            POPUP.with(|p| {
                if let Some(s) = p.borrow_mut().as_mut() {
                    let hit = s
                        .rects
                        .iter()
                        .position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                        .filter(|&i| !s.items[i].sep)
                        .map_or(-1, |i| i as i32);
                    if hit != s.hover {
                        s.hover = hit;
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let dpi = GetDpiForWindow(hwnd);
            let (x, y) = (
                dip(lp as i16 as i32, dpi),
                dip((lp >> 16) as i16 as i32, dpi),
            );
            let chosen = POPUP.with(|p| {
                let b = p.borrow();
                let Some(s) = b.as_ref() else { return 0 };
                s.rects
                    .iter()
                    .position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                    .filter(|&i| !s.items[i].sep)
                    .map_or(0, |i| s.items[i].id)
            });
            popup_finish(hwnd, chosen);
            0
        }
        WM_RBUTTONDOWN | WM_MBUTTONDOWN | MENU_FINISH => {
            popup_finish(hwnd, 0);
            0
        }
        WM_KEYDOWN => {
            match wp as u32 {
                x if x == VK_ESCAPE as u32 => popup_finish(hwnd, 0),
                x if x == VK_RETURN as u32 || x == VK_SPACE as u32 => {
                    let chosen = POPUP.with(|p| {
                        let b = p.borrow();
                        let Some(s) = b.as_ref() else { return 0 };
                        if s.hover >= 0 {
                            s.items[s.hover as usize].id
                        } else {
                            0
                        }
                    });
                    popup_finish(hwnd, chosen);
                }
                x if x == VK_DOWN as u32 || x == VK_UP as u32 => {
                    let down = wp as u32 == VK_DOWN as u32;
                    POPUP.with(|p| {
                        if let Some(s) = p.borrow_mut().as_mut() {
                            let n = s.items.len() as i32;
                            let mut i = s.hover;
                            for _ in 0..n.max(1) {
                                i = if down {
                                    if i + 1 >= n {
                                        0
                                    } else {
                                        i + 1
                                    }
                                } else if i - 1 < 0 {
                                    n - 1
                                } else {
                                    i - 1
                                };
                                if i < 0 || !s.items[i as usize].sep {
                                    break;
                                }
                            }
                            s.hover = i;
                        }
                    });
                    InvalidateRect(hwnd, null(), 0);
                }
                _ => {}
            }
            0
        }
        WM_DESTROY => {
            POPUP.with(|p| {
                if let Some(s) = p.borrow_mut().as_mut() {
                    s.done = true;
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
unsafe fn menu_font(dpi: u32) -> HFONT {
    CreateFontW(
        -px(14, dpi),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        ANTIALIASED_QUALITY as u32,
        0,
        wide(ui_font()).as_ptr(),
    )
}
unsafe fn text_w(dc: HDC, font: HFONT, s: &str) -> i32 {
    if s.is_empty() {
        return 0;
    }
    let old = SelectObject(dc, font);
    let mut size = SIZE { cx: 0, cy: 0 };
    GetTextExtentPoint32W(
        dc,
        wide(s).as_ptr(),
        s.encode_utf16().count() as i32,
        &mut size,
    );
    SelectObject(dc, old);
    size.cx
}
pub unsafe fn point(hwnd: HWND, lp: LPARAM) -> POINT {
    if lp == -1 {
        let mut r = rect(0, 0, 0, 0);
        GetWindowRect(hwnd, &mut r);
        POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        }
    } else {
        POINT {
            x: lp as i16 as i32,
            y: (lp >> 16) as i16 as i32,
        }
    }
}
unsafe fn copy(hwnd: HWND, txt: &[u16]) -> bool {
    let block = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(txt));
    if block.is_null() {
        return false;
    }
    let data = GlobalLock(block);
    if data.is_null() {
        GlobalFree(block);
        return false;
    }
    std::ptr::copy_nonoverlapping(txt.as_ptr(), data.cast::<u16>(), txt.len());
    GlobalUnlock(block);
    if OpenClipboard(hwnd) == 0 {
        GlobalFree(block);
        return false;
    }
    let ok = EmptyClipboard() != 0 && !SetClipboardData(13, block).is_null();
    CloseClipboard();
    if !ok {
        GlobalFree(block);
    }
    ok
}
pub unsafe fn file_action(hwnd: HWND, path: &Path, id: i32) {
    let text = |v: &std::ffi::OsStr| v.encode_wide().chain([0]).collect::<Vec<_>>();
    let full = text(path.as_os_str());
    let ok = match id {
        REVEAL => {
            let pidl = ILCreateFromPathW(full.as_ptr());
            let mut success = false;
            if !pidl.is_null() {
                success = SHOpenFolderAndSelectItems(pidl, 0, null(), 0) >= 0;
                ILFree(pidl);
            }
            success
                || path.parent().is_some_and(|dir| {
                    ShellExecuteW(
                        hwnd,
                        wide("open").as_ptr(),
                        text(dir.as_os_str()).as_ptr(),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    ) as isize
                        > 32
                })
        }
        PATH => copy(hwnd, &full),
        NAME => copy(hwnd, &text(path.file_name().unwrap_or_default())),
        PROPERTIES => properties::show(hwnd, path),
        _ => return,
    };
    if !ok {
        MessageBoxW(
            hwnd,
            wide(tr(
                "Windows no pudo completar la acción sobre este archivo.",
            ))
            .as_ptr(),
            wide("RustyMedia").as_ptr(),
            MB_ICONWARNING,
        );
    }
}
pub unsafe fn library(hwnd: HWND, lp: LPARAM) {
    let pt = point(hwnd, lp);
    let mut client = pt;
    ScreenToClient(hwnd, &mut client);
    let d = GetDpiForWindow(hwnd);
    let file = APP.with_borrow_mut(|s| {
        if lp != -1 {
            let id = s.hit(dip(client.x, d), dip(client.y, d));
            if id < 100 {
                return None;
            }
            s.selected = (id - 100) as usize;
        }
        s.editing = false;
        s.play()
    });
    let Some(path) = file else { return };
    refresh(hwnd);
    UpdateWindow(hwnd);
    let m = Menu::new();
    m.add(OPEN, "Abrir en ventana nueva\tIntro");
    m.sep();
    m.files();
    match m.run(hwnd, pt) {
        OPEN => open_file(hwnd, path),
        id => file_action(hwnd, &path, id),
    }
}

#[test]
fn library_menu_commands() {
    unsafe {
        let m = Menu::new();
        m.add(OPEN, "Abrir en ventana nueva\tIntro");
        m.sep();
        m.files();
        let items = m.items.borrow();
        let cmds = items.iter().filter(|i| !i.sep).collect::<Vec<_>>();
        assert_eq!(
            cmds.iter().map(|i| i.id).collect::<Vec<_>>(),
            [OPEN, REVEAL, PATH, NAME, PROPERTIES]
        );
        assert_eq!(cmds[0].shortcut, "Intro");
        assert!(cmds.iter().all(|i| !i.icon().is_empty()));
    }
}
