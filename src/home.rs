use super::{open_one, select, wide};
mod engine;
mod menu;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
fn px(v: i32, d: u32) -> i32 {
    (v as f64 * d as f64 / 96.).round() as i32
}
fn dip(v: i32, d: u32) -> i32 {
    (v as f64 * 96. / d.max(1) as f64).round() as i32
}
fn ui_font() -> &'static str {
    // La misma fuente predeterminada que usa RustyFiles en esta máquina.
    static FONT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    *FONT.get_or_init(|| {
        if Path::new(r"C:\Windows\Fonts\SegUIVar.ttf").exists() {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        }
    })
}
unsafe fn monitor_hz(hwnd: HWND) -> u32 {
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFOEXW = std::mem::zeroed();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let mut dm: DEVMODEW = std::mem::zeroed();
    dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
    if GetMonitorInfoW(mon, &mut info.monitorInfo) != 0
        && EnumDisplaySettingsW(info.szDevice.as_ptr(), u32::MAX, &mut dm) != 0
        && dm.dmDisplayFrequency > 0
    {
        dm.dmDisplayFrequency
    } else {
        60
    }
}
fn frame_interval(hz: u32) -> u32 {
    (1000. / hz.max(1) as f64).round().clamp(1., 50.) as u32
}
unsafe fn resize_dpi(hwnd: HWND, lp: LPARAM) {
    let r = *(lp as *const RECT);
    SetWindowPos(
        hwnd,
        null_mut(),
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    refresh(hwnd);
}
#[test]
fn scale_roundtrip() {
    for d in [96, 120, 144, 168, 192, 240] {
        for v in -12..1500 {
            assert_eq!(dip(px(v, d), d), v);
        }
    }
}

pub mod viewer;
use windows_sys::Win32::{System::Registry::*, UI::Controls::MARGINS};
#[derive(Copy, Clone, PartialEq)]
struct Theme {
    dark: bool,
    accent: u32,
    glass: bool,
}
thread_local! {static THEME:std::cell::Cell<Theme>=const {std::cell::Cell::new(Theme{dark:true,accent:0x77bfff,glass:false})};}
unsafe fn palette() -> Theme {
    let mut bytes = [0u8; 32];
    let mut size = 32u32;
    let accent = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent");
    let settings = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let read = |name: &str, default: u32| {
        let mut out = default;
        let mut len = 4;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            settings.as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut out as *mut u32).cast(),
            &mut len,
        ) == 0
        {
            out
        } else {
            default
        }
    };
    let dark = read("AppsUseLightTheme", 0) == 0;
    let index = if dark { 4 } else { 16 };
    let color = if RegGetValueW(
        HKEY_CURRENT_USER,
        accent.as_ptr(),
        wide("AccentPalette").as_ptr(),
        RRF_RT_REG_BINARY,
        null_mut(),
        bytes.as_mut_ptr().cast(),
        &mut size,
    ) == 0
        && size >= 20
    {
        u32::from_be_bytes([0, bytes[index], bytes[index + 1], bytes[index + 2]])
    } else if dark {
        0x60cdff
    } else {
        0x0067c0
    };
    Theme {
        dark,
        accent: color,
        glass: read("EnableTransparency", 1) != 0,
    }
}
unsafe fn apply_theme(hwnd: HWND) {
    apply_window_theme(hwnd, true);
}
unsafe fn corner_pref(hwnd: HWND, square: bool) {
    // 1 = DONOTROUND, 2 = DOROUND (33 = DWMWA_WINDOW_CORNER_PREFERENCE).
    let corner: i32 = if square { 1 } else { 2 };
    DwmSetWindowAttribute(hwnd, 33, (&corner as *const i32).cast(), 4);
}
unsafe fn apply_window_theme(hwnd: HWND, allow_glass: bool) {
    let mut t = palette();
    let dark = t.dark as i32;
    DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4);
    // Esquinas redondeadas de Windows 11 (en Windows 10 la llamada se ignora);
    // maximizada la ventana va recta, sin huecos en las esquinas superiores.
    corner_pref(hwnd, IsZoomed(hwnd) != 0);
    let material = if allow_glass && t.glass {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_NONE
    };
    let ok = DwmSetWindowAttribute(
        hwnd,
        DWMWA_SYSTEMBACKDROP_TYPE as u32,
        (&material as *const i32).cast(),
        4,
    ) >= 0;
    let n = if allow_glass && ok && t.glass { -1 } else { 0 };
    // En ventanas con barra de título se reserva su franja: DWM la pinta sólida y los
    // botones minimizar/maximizar/cerrar mantienen contraste sobre el fondo con desenfoque.
    let has_caption = (GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & 0x00C0_0000) != 0;
    let top = if n < 0 && has_caption {
        GetSystemMetrics(SM_CYCAPTION) + GetSystemMetrics(SM_CYSIZEFRAME)
    } else {
        n
    };
    let margins = MARGINS {
        cxLeftWidth: n,
        cxRightWidth: n,
        cyTopHeight: top,
        cyBottomHeight: n,
    };
    let extended = DwmExtendFrameIntoClientArea(hwnd, &margins) >= 0;
    if allow_glass {
        t.glass = n < 0 && extended;
    }
    THEME.set(t);
    refresh(hwnd);
}
fn tone(c: u32) -> u32 {
    let t = THEME.get();
    match c {
        ORANGE => t.accent,
        0xffb578 => ((t.accent & 0xfefefe) >> 1) + if t.dark { 0x7f7f7f } else { 0x121212 },
        0x231a12 | 0x281a10 => {
            if ((t.accent >> 16) * 299 + ((t.accent >> 8) & 255) * 587 + (t.accent & 255) * 114)
                > 138000
            {
                0x101010
            } else {
                0xffffff
            }
        }
        _ if t.dark => c,
        WHITE => 0x17171b,
        MUTED => 0x494850,
        0x202124 | 0x212225 => 0xf7f7f9,
        0x17181b => 0xefeff3,
        0x191a1d => 0xfafafd,
        0x292b30 => 0xffffff,
        0x323336 => 0xdfdfe6,
        0x27282c | 0x303136 | 0x393a40 => 0xe7e7ed,
        0x323337 | 0x37383d => 0xd2d2da,
        0x37312e => 0xe4e4eb,
        _ => c,
    }
}
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ffi::c_void,
    io::Write,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Com::*, LibraryLoader::*},
        UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

fn history() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join(r"RustyMedia\recent.txt")
}
fn history_len() -> u64 {
    history().metadata().map(|m| m.len()).unwrap_or(0)
}
pub fn remember(p: &Path) {
    if let Some(parent) = history().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if history_len() > 256 * 1024 {
        if let Ok(t) = std::fs::read_to_string(history()) {
            let mut last = t.lines().rev().take(120).collect::<Vec<_>>();
            last.reverse();
            let _ = std::fs::write(history(), last.join("\n") + "\n");
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(history())
    {
        let _ = f.write_all(format!("{}\n", p.display()).as_bytes());
    }
}
fn kind(p: &Path) -> usize {
    let ext = p
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    static TYPES: std::sync::OnceLock<HashMap<&'static str, usize>> = std::sync::OnceLock::new();
    TYPES
        .get_or_init(|| {
            include_str!("../formats.txt")
                .lines()
                .enumerate()
                .flat_map(|(i, s)| {
                    s.split_once('=')
                        .unwrap()
                        .1
                        .split_whitespace()
                        .map(move |ext| (ext, i + 1))
                })
                .collect()
        })
        .get(ext.as_str())
        .copied()
        .unwrap_or(0)
}
fn folders_path() -> PathBuf {
    history().with_file_name("folders.txt")
}
fn read_custom_folders() -> [Option<PathBuf>; 3] {
    let mut out: [Option<PathBuf>; 3] = [None, None, None];
    if let Ok(t) = std::fs::read_to_string(folders_path()) {
        for line in t.lines() {
            if let Some((k, v)) = line.split_once('=') {
                let i = match k {
                    "video" => 0,
                    "music" => 1,
                    "images" => 2,
                    _ => continue,
                };
                let v = v.trim();
                if !v.is_empty() {
                    out[i] = Some(PathBuf::from(v));
                }
            }
        }
    }
    out
}
fn save_custom_folders(custom: &[Option<PathBuf>; 3]) {
    if let Some(parent) = folders_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let v = |i: usize| {
        custom[i]
            .as_ref()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
    };
    let _ = std::fs::write(
        folders_path(),
        format!("video={}\nmusic={}\nimages={}\n", v(0), v(1), v(2)),
    );
}
unsafe fn resolve_folders() -> ([PathBuf; 3], [Option<PathBuf>; 3]) {
    let custom = read_custom_folders();
    let known = [
        folder(&FOLDERID_Videos),
        folder(&FOLDERID_Music),
        folder(&FOLDERID_Pictures),
    ];
    let mut eff = [PathBuf::new(), PathBuf::new(), PathBuf::new()];
    for i in 0..3 {
        eff[i] = match &custom[i] {
            Some(p) if p.is_dir() => p.clone(),
            _ => known[i].clone().unwrap_or_default(),
        };
    }
    (eff, custom)
}
unsafe extern "system" fn browse_init(hwnd: HWND, msg: u32, _lp: LPARAM, data: LPARAM) -> i32 {
    if msg == 1 {
        // BFFM_INITIALIZED: selecciona la carpeta actual en el diálogo.
        SendMessageW(hwnd, 0x0402, 1, data);
    }
    0
}
unsafe fn pick_folder(hwnd: HWND, current: &Path) -> Option<PathBuf> {
    match super::dialog_mode() {
        1 => match super::pick_folder_dialog_windows(
            hwnd,
            tr("Carpeta predeterminada de la sección"),
            current,
        ) {
            Ok(p) => p,
            Err(_) => pick_folder_shell(hwnd, current),
        },
        2 => pick_folder_shell(hwnd, current),
        // Diálogo estándar (el de RustyFiles si está registrado); respaldo al explorador clásico.
        _ => match super::pick_folder_dialog(hwnd, tr("Carpeta predeterminada de la sección"), current) {
            Ok(p) => p,
            Err(_) => pick_folder_shell(hwnd, current),
        },
    }
}
unsafe fn pick_folder_shell(hwnd: HWND, current: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let title = wide(tr("Carpeta predeterminada de la sección"));
    let cur = wide(&current.to_string_lossy());
    let mut info: BROWSEINFOW = std::mem::zeroed();
    info.hwndOwner = hwnd;
    info.lpszTitle = title.as_ptr();
    info.ulFlags = 0x0041; // BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE
    info.lpfn = Some(browse_init);
    info.lParam = cur.as_ptr() as LPARAM;
    let pidl = SHBrowseForFolderW(&info);
    if pidl.is_null() {
        return None;
    }
    let mut buf = vec![0u16; 32768];
    let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr()) != 0;
    ILFree(pidl.cast());
    if !ok {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}
fn under_dir(p: &Path, dir: &Path) -> bool {
    let p = p.to_string_lossy().to_lowercase();
    let mut d = dir.to_string_lossy().to_lowercase();
    while d.ends_with('\\') {
        d.pop();
    }
    p.starts_with(&d)
        && p.get(d.len()..)
            .map_or(false, |rest| rest.starts_with('\\'))
}
fn in_section(p: &Path, folders: &[PathBuf; 3], mode: usize) -> bool {
    // Sin carpeta efectiva disponible se conserva el filtro por tipo.
    if !(1..=3).contains(&mode) {
        return true;
    }
    let d = &folders[mode - 1];
    d.as_os_str().is_empty() || under_dir(p, d)
}
unsafe fn folder(id: &GUID) -> Option<PathBuf> {
    let mut p = null_mut();
    if SHGetKnownFolderPath(id, 0, null_mut(), &mut p) < 0 {
        return None;
    }
    let mut len = 0;
    while *p.add(len) != 0 {
        len += 1;
    }
    let dir = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
    CoTaskMemFree(p.cast());
    Some(dir.into())
}
#[repr(C)]
struct Startup {
    version: u32,
    callback: usize,
    disable_thread: i32,
    disable_codecs: i32,
}
#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const Startup, output: *mut c_void) -> i32;
    fn GdipLoadImageFromFile(file: *const u16, result: *mut *mut c_void) -> i32;
    fn GdipGetImageWidth(image: *mut c_void, out: *mut u32) -> i32;
    fn GdipGetImageHeight(image: *mut c_void, out: *mut u32) -> i32;
    fn GdipGetImageThumbnail(
        image: *mut c_void,
        w: u32,
        h: u32,
        out: *mut *mut c_void,
        callback: usize,
        data: usize,
    ) -> i32;
    fn GdipCreateHBITMAPFromBitmap(image: *mut c_void, out: *mut HBITMAP, background: u32) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
}
unsafe fn graphics_available() -> bool {
    static START: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *START.get_or_init(|| {
        let mut t = 0;
        let startup = Startup {
            version: 1,
            callback: 0,
            disable_thread: 0,
            disable_codecs: 1,
        };
        GdiplusStartup(&mut t, &startup, null_mut());
        t
    }) != 0
}
unsafe fn picture(path: &Path) -> isize {
    if !graphics_available() {
        return 0;
    }
    let mut img = null_mut();
    let mut small = null_mut();
    let mut b = null_mut();
    if GdipLoadImageFromFile(wide(&path.to_string_lossy()).as_ptr(), &mut img) != 0 {
        return 0;
    }
    let (mut w, mut h) = (0, 0);
    GdipGetImageWidth(img, &mut w);
    GdipGetImageHeight(img, &mut h);
    if w > 0 && h > 0 {
        let factor = (512. / w.max(h) as f64).min(1.);
        if GdipGetImageThumbnail(
            img,
            (w as f64 * factor).max(1.) as u32,
            (h as f64 * factor).max(1.) as u32,
            &mut small,
            0,
            0,
        ) == 0
        {
            GdipCreateHBITMAPFromBitmap(small, &mut b, 0xff292a30);
            GdipDisposeImage(small);
        }
    }
    GdipDisposeImage(img);
    b as isize
}
fn thumb_cache_file(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    mix(path.to_string_lossy().as_bytes());
    mix(&meta.len().to_le_bytes());
    let secs = meta
        .modified()
        .ok()
        .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    mix(&secs.to_le_bytes());
    Some(
        history()
            .parent()?
            .join(".thumbs")
            .join(format!("{hash:016x}.bmp")),
    )
}
unsafe fn bitmap_from_file(path: &Path) -> isize {
    if !graphics_available() {
        return 0;
    }
    let mut img = null_mut();
    let mut b = null_mut();
    if GdipLoadImageFromFile(wide(&path.to_string_lossy()).as_ptr(), &mut img) != 0 {
        return 0;
    }
    GdipCreateHBITMAPFromBitmap(img, &mut b, 0xff292a30);
    GdipDisposeImage(img);
    b as isize
}
unsafe fn save_bitmap_cache(file: &Path, hbmp: isize) {
    let mut dims: BITMAP = std::mem::zeroed();
    if GetObjectW(
        hbmp as HBITMAP,
        std::mem::size_of::<BITMAP>() as i32,
        (&mut dims as *mut BITMAP).cast(),
    ) == 0
        || dims.bmWidth < 1
        || dims.bmHeight < 1
    {
        return;
    }
    let (w, h) = (dims.bmWidth, dims.bmHeight);
    let dc = CreateCompatibleDC(null_mut());
    if dc.is_null() {
        return;
    }
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biSizeImage = (w * h * 4) as u32;
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(
        dc,
        hbmp as HBITMAP,
        0,
        h as u32,
        buf.as_mut_ptr().cast(),
        &mut info,
        0,
    );
    DeleteDC(dc);
    if lines == 0 {
        return;
    }
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut out = Vec::with_capacity(54 + buf.len());
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + buf.len()) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(std::slice::from_raw_parts(
        (&info.bmiHeader as *const BITMAPINFOHEADER).cast(),
        std::mem::size_of::<BITMAPINFOHEADER>(),
    ));
    out.extend_from_slice(&buf);
    let _ = std::fs::write(file, out);
}
unsafe fn thumbnail(path: &Path) -> isize {
    if let Some(c) = thumb_cache_file(path) {
        if c.is_file() {
            let b = bitmap_from_file(&c);
            if b != 0 {
                return b;
            }
        }
    }
    let b = thumbnail_extract(path);
    if b != 0 {
        if let Some(c) = thumb_cache_file(path) {
            save_bitmap_cache(&c, b);
        }
    }
    b
}
// Shell thumbnail extraction stays on the background COM threads.
unsafe fn thumbnail_extract(path: &Path) -> isize {
    if matches!(
        path.extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpeg" | "jpg" | "tif" | "tiff" | "gif" | "bmp" | "jfif"
    ) {
        let b = picture(path);
        if b != 0 {
            return b;
        }
    }
    type Obj = *mut c_void;
    #[repr(C)]
    struct Factory {
        query: usize,
        addref: usize,
        release: unsafe extern "system" fn(Obj) -> u32,
        get: unsafe extern "system" fn(Obj, SIZE, u32, *mut HBITMAP) -> i32,
    }
    let iid = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
    let mut obj = null_mut();
    if SHCreateItemFromParsingName(
        wide(&path.to_string_lossy()).as_ptr(),
        null_mut(),
        &iid,
        &mut obj,
    ) < 0
    {
        return 0;
    }
    let vt = &**(obj as *mut *mut Factory);
    let mut bmp = null_mut();
    (vt.get)(obj, SIZE { cx: 512, cy: 384 }, 8, &mut bmp);
    (vt.release)(obj);
    bmp as isize
}
fn is_thumbnail_cache(p: &Path) -> bool {
    p.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".thumbs"))
}
fn scan(dir: &Path, depth: u8, items: &mut Vec<(u64, PathBuf)>) {
    if is_thumbnail_cache(dir) {
        return;
    }
    if let Ok(rd) = dir.read_dir() {
        for f in rd.flatten().take(3000) {
            if items.len() >= 1500 {
                break;
            }
            let Ok(t) = f.file_type() else { continue };
            if t.is_symlink() {
                continue;
            }
            let p = f.path();
            if depth > 0 && t.is_dir() {
                scan(&p, depth - 1, items);
            } else if t.is_file() && kind(&p) != 0 {
                let date = f
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                items.push((date, p));
            }
        }
    }
}
enum Event {
    Items(Vec<PathBuf>, usize),
    Thumb(PathBuf, u64, isize),
    Changed,
}
fn collect_snapshot(dir: &Path, depth: u8, out: &mut HashSet<PathBuf>) {
    if is_thumbnail_cache(dir) {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for f in rd.flatten().take(3000) {
            if out.len() >= 1500 {
                break;
            }
            let Ok(t) = f.file_type() else { continue };
            if t.is_symlink() {
                continue;
            }
            let p = f.path();
            if depth > 0 && t.is_dir() {
                collect_snapshot(&p, depth - 1, out);
            } else if t.is_file() && kind(&p) > 0 {
                out.insert(p);
            }
        }
    }
}
fn folders_snapshot(folders: &[PathBuf; 3], custom: &[Option<PathBuf>; 3]) -> HashSet<PathBuf> {
    let mut out = HashSet::new();
    for (i, depth) in [(0usize, 1u8), (1, 2), (2, 1)] {
        let d = &folders[i];
        if d.as_os_str().is_empty() {
            continue;
        }
        if custom[i].is_none() && d.to_string_lossy().starts_with(r"\\") {
            continue;
        }
        collect_snapshot(d, depth, &mut out);
    }
    out
}
fn watch_folders(tx: Sender<Event>) {
    std::thread::spawn(move || unsafe {
        use windows_sys::Win32::{
            Storage::FileSystem::FindNextChangeNotification,
            System::Threading::WaitForSingleObject,
        };
        struct ChangeHandle(HANDLE);
        impl Drop for ChangeHandle {
            fn drop(&mut self) {
                if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                    unsafe {
                        windows_sys::Win32::Storage::FileSystem::FindCloseChangeNotification(
                            self.0,
                        );
                    }
                }
            }
        }
        fn build(
            resolved: &([PathBuf; 3], [Option<PathBuf>; 3]),
        ) -> (Vec<ChangeHandle>, bool) {
            use windows_sys::Win32::Storage::FileSystem::{
                FindFirstChangeNotificationW, FILE_NOTIFY_CHANGE_DIR_NAME,
                FILE_NOTIFY_CHANGE_FILE_NAME,
            };
            let mut handles = Vec::new();
            let mut fallback = false;
            let mut seen = HashSet::new();
            for i in 0..3 {
                let d = &resolved.0[i];
                if d.as_os_str().is_empty() {
                    continue;
                }
                // Igual que folders_snapshot: red automática fuera y personalizada
                // dentro; .thumbs se excluye al tomar la snapshot.
                if resolved.1[i].is_none() && d.to_string_lossy().starts_with(r"\\") {
                    continue;
                }
                if !seen.insert(d.clone()) {
                    continue;
                }
                if !d.is_dir() {
                    fallback = true;
                    continue;
                }
                let name = wide(&d.to_string_lossy());
                let h = unsafe {
                    FindFirstChangeNotificationW(
                        name.as_ptr(),
                        1,
                        FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                    )
                };
                if h.is_null() || h == INVALID_HANDLE_VALUE {
                    fallback = true;
                } else {
                    handles.push(ChangeHandle(h));
                }
            }
            (handles, fallback)
        }
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let mut resolved = resolve_folders();
        let (mut handles, mut fallback) = build(&resolved);
        let mut sent: Option<HashSet<PathBuf>> = None;
        let mut prev: Option<HashSet<PathBuf>> = None;
        let mut pending = false;
        let mut force = true;
        let mut last_backup = std::time::Instant::now();
        let mut tick = 0u32;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(700));
            tick += 1;
            if tick % 10 == 0 {
                let next = resolve_folders();
                if next != resolved {
                    resolved = next;
                    (handles, fallback) = build(&resolved);
                    force = true;
                }
            }
            let backup_due = last_backup.elapsed() >= std::time::Duration::from_secs(30);
            if backup_due {
                last_backup = std::time::Instant::now();
                if fallback {
                    (handles, fallback) = build(&resolved);
                    force = true;
                }
            }
            let mut signalled = false;
            if !fallback {
                let mut failed = false;
                for h in &handles {
                    let r = WaitForSingleObject(h.0, 0);
                    if r == WAIT_OBJECT_0 {
                        signalled = true;
                        // Rearma la vigilancia; si falla, se reintenta abajo.
                        if FindNextChangeNotification(h.0) == 0 {
                            failed = true;
                        }
                    } else if r == WAIT_FAILED {
                        failed = true;
                    }
                }
                if failed {
                    (handles, fallback) = build(&resolved);
                    force = true;
                    signalled = true;
                }
            }
            // Sin señal no hay snapshot; con señal, con confirmación pendiente,
            // con respaldo de 30 s o en fallback se toma y se aplica el debounce.
            if !(fallback || signalled || pending || force || backup_due) {
                continue;
            }
            let cur = folders_snapshot(&resolved.0, &resolved.1);
            let Some(sent_set) = sent.as_ref() else {
                sent = Some(cur.clone());
                prev = Some(cur);
                pending = false;
                force = false;
                continue;
            };
            if prev.as_ref() != Some(&cur) {
                prev = Some(cur);
                pending = true;
                force = false;
                continue;
            }
            pending = false;
            force = false;
            if cur != *sent_set {
                if tx.send(Event::Changed).is_err() {
                    break;
                }
                sent = Some(cur);
            }
        }
        drop(handles);
        CoUninitialize();
    });
}
#[test]
fn watch_folders_notifies_new_file() {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{
            FindCloseChangeNotification, FindFirstChangeNotificationW,
            FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        },
        System::Threading::WaitForSingleObject,
    };
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir =
        std::env::temp_dir().join(format!("rustymedia-watch-{}-{unique}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let name = wide(&dir.to_string_lossy());
    let handle = unsafe {
        FindFirstChangeNotificationW(
            name.as_ptr(),
            1,
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
        )
    };
    let valid = !handle.is_null() && handle != INVALID_HANDLE_VALUE;
    let mut signalled = false;
    if valid {
        std::fs::write(dir.join("nuevo.txt"), b"x").unwrap();
        for _ in 0..500 {
            if unsafe { WaitForSingleObject(handle, 0) } == 0 {
                signalled = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe { FindCloseChangeNotification(handle); }
    }
    let _ = std::fs::remove_file(dir.join("nuevo.txt"));
    let _ = std::fs::remove_dir(&dir);
    assert!(valid && signalled);
}
fn load(tx: Sender<Event>) {
    std::thread::spawn(move || unsafe {
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let mut seen = HashSet::new();
        let mut v: Vec<PathBuf> = std::fs::read_to_string(history())
            .unwrap_or_default()
            .lines()
            .rev()
            .take(300)
            .map(PathBuf::from)
            .filter(|p| {
                !p.to_string_lossy().starts_with(r"\\")
                    && !is_thumbnail_cache(p)
                    && kind(p) > 0
                    && p.is_file()
                    && seen.insert(p.clone())
            })
            .take(60)
            .collect();
        let recent = v.len();
        let mut items = vec![];
        let (folders, custom) = resolve_folders();
        for (i, depth) in [(0usize, 1u8), (1, 2), (2, 1)] {
            let d = &folders[i];
            if d.as_os_str().is_empty() {
                continue;
            }
            // Las carpetas conocidas de red se omiten; una personalizada se escanea tal cual.
            if custom[i].is_none() && d.to_string_lossy().starts_with(r"\\") {
                continue;
            }
            scan(d, depth, &mut items);
        }
        items.sort_by(|a, b| b.0.cmp(&a.0));
        v.extend(
            items
                .into_iter()
                .map(|(_, p)| p)
                .filter(|p| seen.insert(p.clone())),
        );
        let _ = tx.send(Event::Items(v, recent));
        CoUninitialize();
    });
}
mod grid;
mod properties;
use super::lang::{self, tr};
struct Home {
    items: Vec<PathBuf>,
    recent: usize,
    mode: usize,
    selected: usize,
    grid: grid::Grid,
    scroll: i32,
    maxscroll: i32,
    cols: i32,
    history_size: u64,
    query: String,
    editing: bool,
    hover: i32,
    buttons: Vec<(RECT, i32)>,
    loaded: bool,
    reload_pending: bool,
    thumbs: HashMap<PathBuf, isize>,
    thumb_retain: HashSet<PathBuf>,
    thumb_pending: HashSet<PathBuf>,
    thumb_plan: Option<(usize, String, grid::ThumbPlan)>,
    thumb_gen: u64,
    thumb_clock: Arc<AtomicU64>,
    folders: [PathBuf; 3],
    custom: [Option<PathBuf>; 3],
    dialog_mode: u8,
    anim_start: Option<std::time::Instant>,
    anim_interval: u32,
    motion: bool,
    collapsed: bool,
    side_start: Option<std::time::Instant>,
    side_from: i32,
    // Grid geometry frozen while the sidebar animates, so card caches stay
    // valid and each frame is a cheap blit at monitor refresh.
    frozen_grid: Option<(i32, i32, i32, i32)>,
    indicator_from: i32,
    rx: Receiver<Event>,
    tx: Sender<Event>,
    request: Sender<(u64, PathBuf)>,
}
impl Home {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (request, work) = mpsc::channel::<(u64, PathBuf)>();
        let work = std::sync::Arc::new(std::sync::Mutex::new(work));
        let thumb_clock = Arc::new(AtomicU64::new(0));
        for _ in 0..4 {
            let work = work.clone();
            let notify = tx.clone();
            let clock = thumb_clock.clone();
            std::thread::spawn(move || unsafe {
                CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
                loop {
                    let (gen, p) = match work.lock().unwrap_or_else(|e| e.into_inner()).recv() {
                        Ok(v) => v,
                        Err(_) => break,
                    };
                    // Queued work from a superseded window is dropped, not extracted.
                    if gen != clock.load(Ordering::Relaxed) {
                        continue;
                    }
                    let b = thumbnail(&p);
                    if notify.send(Event::Thumb(p, gen, b)).is_err() {
                        if b != 0 {
                            DeleteObject(b as HBITMAP);
                        }
                        break;
                    }
                }
                CoUninitialize();
            });
        }
        load(tx.clone());
        watch_folders(tx.clone());
        let (folders, custom) = unsafe { resolve_folders() };
        Self {
            items: vec![],
            recent: 0,
            mode: 0,
            selected: 0,
            grid: Default::default(),
            scroll: 0,
            maxscroll: 0,
            cols: 4,
            history_size: history_len(),
            query: String::new(),
            editing: false,
            hover: -1,
            buttons: vec![],
            loaded: false,
            reload_pending: false,
            thumbs: HashMap::new(),
            thumb_retain: HashSet::new(),
            thumb_pending: HashSet::new(),
            thumb_plan: None,
            thumb_gen: 0,
            thumb_clock,
            folders: folders.clone(),
            custom,
            dialog_mode: super::dialog_mode(),
            anim_start: None,
            anim_interval: 16,
            motion: unsafe { motion_enabled() },
            collapsed: false,
            side_start: None,
            side_from: 226,
            frozen_grid: None,
            indicator_from: row_y(0),
            rx,
            tx,
            request,
        }
    }
    fn edit_search(&mut self, ch: char) -> bool {
        if !self.editing || self.collapsed || self.mode == 5 {
            return false;
        }
        if ch == '\u{8}' {
            if self.query.pop().is_none() {
                return false;
            }
        } else if !ch.is_control() && self.query.len() + ch.len_utf8() <= 160 {
            self.query.push(ch);
        } else {
            return false;
        }
        self.reset();
        true
    }
    fn visible(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                (self.mode == 0
                    || (self.mode == kind(p) && in_section(p, &self.folders, self.mode))
                    || self.mode == 4 && *i < self.recent)
                    && (q.is_empty()
                        || p.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase()
                            .contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn bump_thumb_gen(&mut self) {
        self.thumb_gen = self.thumb_gen.wrapping_add(1);
        self.thumb_clock.store(self.thumb_gen, Ordering::Relaxed);
        self.thumb_pending.clear();
    }
    fn reset(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        self.grid.reset();
        self.hover = -1;
        // A new list/view makes queued and in-flight results obsolete; retained
        // bitmaps stay in `thumbs` until the next window sync prunes them.
        self.thumb_plan = None;
        self.thumb_retain.clear();
        self.bump_thumb_gen();
    }
    // Delete each distinct evicted handle once, after purging its resampled
    // frames and painted cards so a recycled HBITMAP can never alias them.
    // A handle still shared by a retained path (the fake shared bitmap in
    // `measure_library_frames`) is neither purged nor deleted here.
    unsafe fn release_handles(&mut self, handles: &[isize]) {
        let mut seen = HashSet::new();
        for &h in handles {
            if h == 0 || !seen.insert(h) {
                continue;
            }
            if self.thumbs.values().any(|&v| v == h) {
                continue;
            }
            canvas::purge_handle(h);
            self.grid.cards.purge_source(h);
            DeleteObject(h as HBITMAP);
        }
    }
    fn queue_thumb(&mut self, ids: &[usize], pos: usize) {
        let Some(&i) = ids.get(pos) else { return };
        let p = self.items[i].clone();
        if self.thumbs.contains_key(&p) || !self.thumb_pending.insert(p.clone()) {
            return;
        }
        if self.request.send((self.thumb_gen, p.clone())).is_err() {
            self.thumb_pending.remove(&p);
        }
    }
    // Apply the moving window only when its plan changes: visible rows
    // first, then two preload rows outwards. Scans the window slice and the
    // (bounded) retained map only, never the whole library, and not on hover.
    unsafe fn sync_thumbs(&mut self, ids: &[usize], cols: i32, stride: i32, visible_h: i32) {
        let plan = grid::thumb_plan(self.scroll, stride, visible_h, cols, ids.len());
        if self
            .thumb_plan
            .as_ref()
            .is_some_and(|(m, q, p)| *m == self.mode && *q == self.query && *p == plan)
        {
            return;
        }
        self.thumb_plan = Some((self.mode, self.query.clone(), plan));
        self.bump_thumb_gen();
        let retain: HashSet<PathBuf> = ids[plan.retain_start..plan.retain_end]
            .iter()
            .map(|&i| self.items[i].clone())
            .collect();
        let mut dead = Vec::new();
        self.thumbs.retain(|p, b| {
            if retain.contains(p) {
                true
            } else {
                if *b != 0 {
                    dead.push(*b);
                }
                false
            }
        });
        self.thumb_retain = retain;
        self.release_handles(&dead);
        let cols = cols.max(1) as usize;
        for pos in plan.vis_start..plan.vis_end {
            self.queue_thumb(ids, pos);
        }
        let vis_row0 = plan.vis_start / cols;
        for r in (plan.want_start / cols..vis_row0).rev() {
            let a = (r * cols).max(plan.want_start);
            let b = ((r + 1) * cols).min(plan.vis_start);
            for pos in a..b {
                self.queue_thumb(ids, pos);
            }
        }
        if plan.vis_end > 0 && plan.want_end > plan.vis_end {
            let first_below = (plan.vis_end - 1) / cols + 1;
            let last_below = (plan.want_end - 1) / cols;
            for r in first_below..=last_below {
                let a = (r * cols).max(plan.vis_end);
                let b = ((r + 1) * cols).min(plan.want_end);
                for pos in a..b {
                    self.queue_thumb(ids, pos);
                }
            }
        }
    }
    fn progress(&self) -> f64 {
        self.anim_start
            .map_or(1., |t| (t.elapsed().as_secs_f64() / 0.22).min(1.))
    }
    fn indicator(&self) -> i32 {
        let target = row_y(ORDER.iter().position(|&i| i == self.mode).unwrap_or(0));
        self.indicator_from
            + ((target - self.indicator_from) as f64 * ease_out(self.progress())).round() as i32
    }
    unsafe fn run_motion(&mut self, hwnd: HWND, sidebar: bool) {
        if !self.motion {
            return;
        }
        if sidebar {
            self.side_start = Some(std::time::Instant::now())
        } else {
            self.anim_start = Some(std::time::Instant::now())
        }
        self.anim_interval = frame_interval(monitor_hz(hwnd));
        // Advance on the DwmFlush frame clock (one step per monitor refresh),
        // not on a WM_TIMER, which arrives late and off the vblank.
        self.kick(hwnd);
    }
    unsafe fn toggle_side(&mut self, hwnd: HWND, w: i32) {
        self.side_from = self.side_now(expanded_width(w));
        if self.side_start.is_none() {
            let full = w - (self.side_from + 30) - 30;
            let (cols, cw, h) = grid::geometry(full, self.grid.target);
            self.frozen_grid = Some((cols, cw, h, h + 65));
        }
        self.collapsed = !self.collapsed;
        self.run_motion(hwnd, true);
    }
    fn side_now(&self, expanded: i32) -> i32 {
        let target = if self.collapsed { 64 } else { expanded };
        match self.side_start {
            Some(t) => {
                let t = (t.elapsed().as_secs_f64() / 0.25).min(1.);
                let x = t * t * (3. - 2. * t);
                self.side_from + ((target - self.side_from) as f64 * x).round() as i32
            }
            None => target,
        }
    }
    fn hit(&self, x: i32, y: i32) -> i32 {
        self.buttons
            .iter()
            .rev()
            .find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map_or(-1, |a| a.1)
    }
    fn play(&self) -> Option<PathBuf> {
        self.visible()
            .get(self.selected)
            .map(|i| self.items[*i].clone())
    }
    fn step(&mut self, n: i32, h: i32) {
        self.selected =
            (self.selected as i32 + n).clamp(0, (self.visible().len() as i32 - 1).max(0)) as usize;
        let y = self.selected as i32 / self.cols * self.grid.stride;
        self.scroll = self
            .scroll
            .min(y)
            .max(y + self.grid.stride - (h - 154))
            .clamp(0, self.maxscroll);
        self.grid.stop_scroll();
    }
}
thread_local! {static APP:RefCell<Home>=RefCell::new(Home::new());}
unsafe fn refresh(hwnd: HWND) {
    InvalidateRect(hwnd, null(), 0);
}
unsafe fn open_file(hwnd: HWND, p: PathBuf) {
    match open_one(p.clone(), 0) {
        Err(e) => {
            MessageBoxW(
                hwnd,
                wide(tr(e)).as_ptr(),
                wide("RustyMedia").as_ptr(),
                MB_ICONWARNING,
            );
        }
        Ok(()) => APP.with_borrow_mut(|s| {
            if let Some(i) = s.items.iter().position(|q| q == &p) {
                s.items.remove(i);
                if i < s.recent {
                    s.recent -= 1
                }
            }
            s.items.insert(0, p);
            s.grid.cards = Default::default();
            s.recent += 1;
            s.history_size = history_len();
            s.reset();
        }),
    }
    refresh(hwnd);
}
unsafe fn action(hwnd: HWND, id: i32, twice: bool) {
    let mut rc: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut rc);
    let mut to_open = None;
    APP.with_borrow_mut(|s| {
        s.editing = id == 10;
        match id {
            0..=5 => {
                let new_mode = id as usize;
                if new_mode != s.mode {
                    s.indicator_from = s.indicator();
                    s.run_motion(hwnd, false);
                }
                s.mode = new_mode;
                s.query.clear();
                s.reset();
            }
            6 | 8 => s.step(id - 7, dip(rc.bottom, GetDpiForWindow(hwnd))),
            7 => to_open = s.play(),
            11 => {
                s.query.clear();
                s.reset();
            }
            10 => {
                if s.collapsed {
                    s.toggle_side(hwnd, dip(rc.right, GetDpiForWindow(hwnd)))
                }
                if s.mode == 5 {
                    s.indicator_from = s.indicator();
                    s.mode = 0;
                    s.run_motion(hwnd, false);
                }
            }
            15..=17 if s.mode != 5 => s.zoom_by(hwnd, id - 16),
            14 => s.toggle_side(hwnd, dip(rc.right, GetDpiForWindow(hwnd))),
            100.. => {
                s.selected = (id - 100) as usize;
                if twice {
                    to_open = s.play();
                }
            }
            _ => {}
        }
    });
    if id == 26 {
        let r = APP.with_borrow(|s| s.buttons.iter().find(|(_, id)| *id == 26).map(|(r, _)| *r));
        if let Some(r) = r {
            let d = GetDpiForWindow(hwnd);
            let mut pt = POINT {
                x: px(r.left, d),
                y: px(r.bottom + 4, d),
            };
            ClientToScreen(hwnd, &mut pt);
            let m = menu::Menu::new();
            for (i, name) in lang::LANGS.iter().enumerate() {
                m.add(40 + i as i32, name);
            }
            let choice = m.run(hwnd, pt) - 40;
            if choice >= 0 && (choice as usize) < lang::LANGS.len() {
                lang::choose(choice as usize);
            }
        }
    }
    if id == 28 {
        let r = APP.with_borrow(|s| {
            s.buttons
                .iter()
                .find(|(_, bid)| *bid == 28)
                .map(|(r, _)| *r)
        });
        if let Some(r) = r {
            let d = GetDpiForWindow(hwnd);
            let mut pt = POINT {
                x: px(r.left, d),
                y: px(r.bottom + 4, d),
            };
            ClientToScreen(hwnd, &mut pt);
            let m = menu::Menu::new();
            m.add(50, tr("Automático"));
            m.add(51, tr("Windows"));
            m.add(52, tr("Clásico"));
            let choice = m.run(hwnd, pt) - 50;
            if (0..3).contains(&choice) {
                super::save_dialog_mode(choice as u8);
                APP.with_borrow_mut(|s| s.dialog_mode = choice as u8);
            }
        }
    }
    if id == 13 {
        to_open = select(hwnd)
    }
    if id == 27 {
        ShellExecuteW(
            hwnd,
            wide("open").as_ptr(),
            wide("ms-settings:defaultapps").as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
    if (20..=25).contains(&id) {
        let i = ((id - 20) / 2) as usize;
        if id % 2 == 0 {
            let current = APP.with_borrow(|s| s.folders[i].clone());
            if let Some(p) = pick_folder(hwnd, &current) {
                APP.with_borrow_mut(|s| {
                    s.custom[i] = Some(p);
                    save_custom_folders(&s.custom);
                    let (folders, _) = unsafe { resolve_folders() };
                    s.folders = folders;
                    s.loaded = false;
                    load(s.tx.clone());
                    s.reset();
                });
            }
        } else {
            APP.with_borrow_mut(|s| {
                s.custom[i] = None;
                save_custom_folders(&s.custom);
                let (folders, _) = unsafe { resolve_folders() };
                s.folders = folders;
                s.loaded = false;
                load(s.tx.clone());
                s.reset();
            });
        }
    }
    if let Some(p) = to_open {
        open_file(hwnd, p)
    }
    refresh(hwnd);
}
// The Windows 11 caption buttons have a 28-DIP hover area when maximized.
// Reserve only the part that the default non-client frame didn't provide.
fn caption_gap(maximized: bool, dpi: u32, caption: i32) -> i32 {
    if maximized {
        (px(28, dpi) - caption).max(0)
    } else {
        0
    }
}

#[test]
fn caption_insets() {
    for (dpi, caption, gap) in [(96, 23, 5), (120, 29, 6), (144, 35, 7), (192, 46, 10)] {
        assert_eq!(caption_gap(true, dpi, caption), gap);
        assert_eq!(caption_gap(false, dpi, caption), 0);
    }
    assert_eq!(caption_gap(true, 120, 40), 0);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            apply_theme(hwnd);
            DragAcceptFiles(hwnd, 1);
            SetTimer(hwnd, 1, 33, None);
            SetTimer(hwnd, 2, 1800, None);
            let hz = monitor_hz(hwnd);
            APP.with_borrow_mut(|s| {
                s.anim_interval = frame_interval(hz)
            });
        }
        WM_GETMINMAXINFO => {
            (*(lp as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: px(780, GetDpiForWindow(hwnd)),
                y: px(560, GetDpiForWindow(hwnd)),
            };
        }
        WM_ERASEBKGND => return 1,
        WM_THEMECHANGED | WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
            apply_theme(hwnd);
            APP.with_borrow_mut(|s| s.motion = motion_enabled());
        }
        WM_SIZE => {
            corner_pref(hwnd, IsZoomed(hwnd) != 0);
            refresh(hwnd)
        }
        WM_DPICHANGED => resize_dpi(hwnd, lp),
        WM_DISPLAYCHANGE | WM_EXITSIZEMOVE | WM_MOVE => {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            APP.with(|app| {
                let Ok(mut s) = app.try_borrow_mut() else { return; };
                if msg != WM_MOVE || monitor != s.grid.monitor {
                    s.grid.monitor = monitor;
                    s.anim_interval = frame_interval(monitor_hz(hwnd));
                }
            });
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_KILLFOCUS | WM_RBUTTONDOWN => {
            APP.with_borrow_mut(|s| s.editing = false);
            refresh(hwnd);
        }
        WM_CONTEXTMENU => menu::library(hwnd, lp),
        WM_SYSKEYDOWN if wp as u16 == VK_RETURN => {
            if let Some(path) = APP.with_borrow(|s| s.play()) {
                properties::show(hwnd, &path);
            }
        }
        WM_TIMER if wp == 6 => {
            KillTimer(hwnd, 6);
            APP.with_borrow(|s| s.save_density());
        }
        grid::FRAME => {
            APP.with_borrow_mut(|s| s.animation_frame(hwnd));
        }
        WM_TIMER => {
            let mut changed = false;
            if wp == 2 {
                changed |= lang::reload();
                APP.with_borrow_mut(|s| {
                    let size = history_len();
                    if s.loaded && size != s.history_size {
                        s.history_size = size;
                        s.loaded = false;
                        load(s.tx.clone());
                    }
                });
            }
            APP.with_borrow_mut(|s| {
                // Let the short sidebar/section transition finish before
                // replacing its layout or rebuilding newly delivered cards.
                if s.anim_start.is_some() || s.side_start.is_some() { return; }
                while let Ok(ev) = s.rx.try_recv() {
                    match ev {
                        Event::Items(v, n) => {
                            changed = true;
                            s.grid.cards = Default::default();
                            s.items = v;
                            s.recent = n;
                            s.loaded = true;
                            s.reset();
                            let keep: HashSet<PathBuf> = s.items.iter().cloned().collect();
                            let mut dead = Vec::new();
                            s.thumbs.retain(|p, b| {
                                if keep.contains(p) {
                                    true
                                } else {
                                    if *b != 0 {
                                        dead.push(*b);
                                    }
                                    false
                                }
                            });
                            // No eager prefetch: the next paint queues only
                            // the visible rows plus two preload rows.
                            unsafe { s.release_handles(&dead) };
                            if s.reload_pending {
                                s.reload_pending = false;
                                s.loaded = false;
                                load(s.tx.clone());
                            }
                        }
                        Event::Thumb(p, gen, b) => {
                            // A result from another generation must not clear
                            // the pending request queued by the current window.
                            if gen == s.thumb_gen {
                                s.thumb_pending.remove(&p);
                            }
                            // Late (superseded window), off-window and duplicate
                            // results are freed instead of retained or leaking
                            // the handle they replace.
                            if gen != s.thumb_gen || !s.thumb_retain.contains(&p) {
                                if b != 0 {
                                    unsafe { s.release_handles(&[b]) };
                                }
                            } else if let Some(&old) = s.thumbs.get(&p) {
                                if old == 0 && b != 0 {
                                    s.thumbs.insert(p, b);
                                } else if b != 0 && b != old {
                                    unsafe { s.release_handles(&[b]) };
                                }
                            } else {
                                s.thumbs.insert(p.clone(), b);
                                // Cached results for offscreen items require no paint.
                                if !changed && b != 0 {
                                    let visible = s.grid.indices.as_ref().is_some_and(|(_,_,ids)| {
                                        s.buttons.iter().any(|(r,id)| *id >= 100 && ids.get((*id-100) as usize)
                                            .is_some_and(|&i| s.items[i] == p && r.bottom > r.top))
                                    });
                                    if visible { s.refresh_grid(hwnd); }
                                }
                            }
                        }
                        Event::Changed => {
                            changed = true;
                            if s.loaded {
                                s.loaded = false;
                                load(s.tx.clone());
                            } else {
                                s.reload_pending = true;
                            }
                        }
                    }
                }
            });
            if changed {
                refresh(hwnd)
            }
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut rc);
            let (w, h) = (rc.right, rc.bottom);
            if w > 0 && h > 0 {
                thread_local! {
                    static BACK: RefCell<Option<(i32, i32, canvas::Buffer)>> = const {RefCell::new(None)};
                }
                BACK.with_borrow_mut(|back| {
                    if !back.as_ref().is_some_and(|(a,b,_)| (*a,*b)==(w,h)) {
                        *back = canvas::Buffer::new(w,h).map(|buf|(w,h,buf));
                    }
                    let Some((_,_,buf)) = back else { return; };
                    let d = GetDpiForWindow(hwnd);
                    let dirty = ps.rcPaint;
                    let mem = buf.dc;
                    let state = SaveDC(mem);
                    IntersectClipRect(mem, dirty.left, dirty.top, dirty.right, dirty.bottom);
                    APP.with_borrow_mut(|s| draw(Canvas(mem,d), s, dip(w,d), dip(h,d)));
                    if THEME.get().glass && dirty.top < px(16,d) {
                        let caption = windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CYCAPTION,d);
                        let gap = caption_gap(IsZoomed(hwnd)!=0,d,caption).min(h);
                        if gap > 0 {
                            PatBlt(mem,0,0,w,gap,BLACKNESS);
                        }
                    }
                    RestoreDC(mem,state);
                    BitBlt(dc,dirty.left,dirty.top,dirty.right-dirty.left,dirty.bottom-dirty.top,
                        mem,dirty.left,dirty.top,SRCCOPY);
                });
            }
            EndPaint(hwnd, &ps);
        }
        0x02A3 => {
            APP.with_borrow_mut(|s| {
                s.grid.pointer = None;
                s.set_hot(hwnd, -1);
            });
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let id = APP.with_borrow(|s| {
                s.hit(
                    dip(lp as i16 as i32, GetDpiForWindow(hwnd)),
                    dip((lp >> 16) as i16 as i32, GetDpiForWindow(hwnd)),
                )
            });
            if msg == WM_MOUSEMOVE {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                SetCursor(LoadCursorW(
                    null_mut(),
                    if id == 10 {
                        IDC_IBEAM
                    } else if id >= 0 {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    },
                ));
                APP.with_borrow_mut(|s| {
                    s.grid.pointer = Some((
                        dip(lp as i16 as i32, GetDpiForWindow(hwnd)),
                        dip((lp >> 16) as i16 as i32, GetDpiForWindow(hwnd)),
                    ));
                    if s.hover != id {
                        s.set_hot(hwnd, id);
                    }
                });
            } else {
                // Un segundo clic rápido llega como DBLCLK en vez de
                // LBUTTONDOWN: también cuenta (p. ej. los botones +/− de
                // las miniaturas). En las tarjetas, `twice` abre el archivo.
                action(hwnd, id, msg == WM_LBUTTONDBLCLK);
            }
        }
        WM_MOUSEWHEEL => {
            APP.with_borrow_mut(|s| {
                let delta = (wp >> 16) as i16 as i32;
                if s.mode == 5 {
                    return;
                }
                if wp & 0x0008 != 0 {
                    s.grid.wheel += delta;
                    if s.grid.wheel.abs() >= 120 {
                        let d = s.grid.wheel / 120;
                        s.grid.wheel %= 120;
                        s.zoom_by(hwnd, d);
                        refresh(hwnd);
                    }
                } else {
                    s.scroll_by(hwnd, delta);
                    s.refresh_grid(hwnd);
                }
            });
        }
        WM_KEYDOWN => {
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            let key = wp as u16;
            if ctrl
                && matches!(
                    key,
                    VK_OEM_MINUS | VK_SUBTRACT | VK_OEM_PLUS | VK_ADD | VK_0
                )
            {
                action(
                    hwnd,
                    match key {
                        VK_OEM_MINUS | VK_SUBTRACT => 15,
                        VK_0 => 16,
                        _ => 17,
                    },
                    false,
                )
            } else if ctrl && key == VK_O {
                action(hwnd, 13, false)
            } else if ctrl && key == VK_B {
                action(hwnd, 14, false)
            } else if key == VK_RETURN {
                action(hwnd, 7, false)
            } else if key == VK_ESCAPE {
                action(hwnd, 11, false)
            } else {
                let mut r: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut r);
                APP.with_borrow_mut(|s| {
                    let n = match key {
                        VK_LEFT => -1,
                        VK_RIGHT => 1,
                        VK_UP => -s.cols,
                        VK_DOWN => s.cols,
                        _ => 0,
                    };
                    if n != 0 {
                        s.step(n, dip(r.bottom, GetDpiForWindow(hwnd)))
                    }
                });
                refresh(hwnd);
            }
        }
        WM_CHAR => {
            // TranslateMessage also delivers Backspace here. Only a click in search activates input.
            if let Some(ch) = char::from_u32(wp as u32) {
                if APP.with_borrow_mut(|s| s.edit_search(ch)) {
                    refresh(hwnd);
                }
            }
        }
        WM_DROPFILES => {
            let drop = wp as HDROP;
            for i in 0..DragQueryFileW(drop, u32::MAX, null_mut(), 0) {
                let mut buf = vec![0u16; 32768];
                let n = DragQueryFileW(drop, i, buf.as_mut_ptr(), buf.len() as u32);
                if n > 0 {
                    open_file(
                        hwnd,
                        PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])),
                    );
                }
            }
            DragFinish(drop);
        }
        WM_DESTROY => {
            if KillTimer(hwnd, 6) != 0 {
                APP.with_borrow(|s| s.save_density());
            }
            KillTimer(hwnd, 1);
            KillTimer(hwnd, 2);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
pub fn show() -> Result<(), &'static str> {
    unsafe {
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let class = wide("RustyMediaHome");
        let inst = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.hInstance = inst;
        wc.lpfnWndProc = Some(proc);
        wc.lpszClassName = class.as_ptr();
        wc.style = CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW;
        wc.hIcon = LoadIconW(inst, 1 as *const u16);
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let w = px(1180, GetDpiForSystem()).min(sw - 64);
        let h = px(760, GetDpiForSystem()).min(sh - 98);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("RustyMedia").as_ptr(),
            WS_OVERLAPPEDWINDOW,
            (sw - w) / 2,
            (sh - h) / 2 - 15,
            w,
            h,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if hwnd.is_null() {
            return Err("No se pudo abrir la página principal.");
        }
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        CoUninitialize();
    }
    Ok(())
}
const WHITE: u32 = 0xf7f7f8;
const MUTED: u32 = 0xb1b3bc;
const ORANGE: u32 = 0xff994f;
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
struct Canvas(HDC, u32);
#[test]
fn ignore_only_thumbnail_cache() {
    assert!(is_thumbnail_cache(Path::new(
        r"C:\Videos\.thumbs\Clip.mp4.bmp"
    )));
    assert!(is_thumbnail_cache(Path::new(r"C:\Fotos\.THUMBS")));
    assert!(!is_thumbnail_cache(Path::new(r"C:\Videos\Clip.mp4")));
    assert!(!is_thumbnail_cache(Path::new(r"C:\Fotos\Album.thumbs.jpg")));
}
#[test]
fn system_colors_have_light_and_dark_variants() {
    let before = THEME.get();
    for dark in [false, true] {
        THEME.set(Theme {
            dark,
            accent: 0x881798,
            glass: true,
        });
        assert_eq!(tone(ORANGE), 0x881798);
        assert_eq!(tone(0x202124), if dark { 0x202124 } else { 0xf7f7f9 });
        assert_ne!(tone(WHITE), tone(0x202124));
    }
    THEME.set(before);
}
#[test]
fn home_render_and_filter() {
    unsafe {
        CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        // Sin la carpeta externa de muestras (checkout limpio) esta prueba no aplica.
        let samples = std::env::current_dir()
            .unwrap()
            .parent()
            .unwrap()
            .join("formats");
        if !samples.join("png.png").is_file() {
            return;
        }
        let mut s = Home::new();
        s.items = [
            "png.png",
            "gif.gif",
            "wav16.wav",
            "mp4.mp4",
            "jpg.jpg",
            "avif.avif",
            "webm.webm",
            "ogg.ogg",
            "wav24.wav",
        ]
        .iter()
        .map(|n| {
            std::env::current_dir()
                .unwrap()
                .parent()
                .unwrap()
                .join("formats")
                .join(n)
        })
        .collect();
        let dir = s.items[0].parent().unwrap().to_owned();
        s.folders = [dir.clone(), dir.clone(), dir];
        s.loaded = true;
        s.recent = 3;
        for p in &s.items {
            s.thumbs.insert(p.clone(), thumbnail(p));
        }
        assert_ne!(s.thumbs[&s.items[0]], 0);
        let (w, h) = (1100, 660);
        let dc = GetDC(null_mut());
        let mem = CreateCompatibleDC(dc);
        let mut info: BITMAPINFO = std::mem::zeroed();
        let a = &mut info.bmiHeader;
        a.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        a.biWidth = w;
        a.biHeight = -h;
        a.biPlanes = 1;
        a.biBitCount = 32;
        let mut pixels = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        assert!(!bmp.is_null());
        let old = SelectObject(mem, bmp);
        draw(Canvas(mem, 96), &mut s, w, h);
        GdiFlush();
        let raw = std::slice::from_raw_parts(pixels.cast::<u8>(), (w * h * 4) as usize);
        std::fs::write("../home.bgra", raw).unwrap();
        assert_eq!(s.hit(1030, 40), 13);
        assert_eq!(s.hit(300, 150), 100);
        assert_eq!(s.hit(32, h - 42), 14);
        assert!(!s.buttons.iter().any(|(_, id)| matches!(id, 6 | 7 | 8 | 12)));
        s.motion = false;
        s.toggle_side(null_mut(), w);
        assert_eq!(s.side_now(226), 64);
        s.hover = 100;
        draw(Canvas(mem, 96), &mut s, w, h);
        assert_eq!(s.hit(102, 145), 100);
        assert_eq!(s.hit(32, 154), 0);
        assert_eq!(s.hit(32, 437), 5);
        assert_eq!(s.hit(32, h - 42), 14);
        s.toggle_side(null_mut(), w);
        assert_eq!(s.side_now(226), 226);
        s.hover = -1;
        assert_eq!(s.visible().len(), 9);
        s.mode = 1;
        assert_eq!(s.visible().len(), 2);
        s.mode = 4;
        assert_eq!(s.visible().len(), 3);
        s.mode = 0;
        s.query = "WAV".into();
        assert_eq!(s.visible().len(), 2);
        s.query = "nada".into();
        assert!(s.play().is_none());
        s.mode = 5;
        s.query.clear();
        draw(Canvas(mem, 96), &mut s, w, h);
        assert_eq!(s.hit(836, 186), 20);
        assert_eq!(s.hit(958, 186), if s.custom[0].is_some() { 21 } else { -1 });
        s.mode = 2;
        assert_eq!(s.visible().len(), 3);
        draw(Canvas(mem, 96), &mut s, 780, 520);
        SelectObject(mem, old);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), dc);
        CoUninitialize();
    }
}
const ICONS: [&str; 6] = [
    "\u{e80f}", "\u{e714}", "\u{e8d6}", "\u{eb9f}", "\u{e81c}", "\u{e713}",
];
const NAMES: [&str; 6] = [
    "Página principal",
    "Vídeos",
    "Música",
    "Imágenes",
    "Recientes",
    "Configuración",
];
const ORDER: [usize; 6] = [0, 4, 1, 2, 3, 5];
unsafe fn motion_enabled() -> bool {
    let mut flag = 1i32;
    SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        (&mut flag as *mut i32).cast(),
        0,
    );
    flag != 0
}
fn expanded_width(w: i32) -> i32 {
    if w > 960 {
        226
    } else {
        192
    }
}
// WinUI deceleration cubic-bezier(.1,.9,.2,1). Invert x by bisection.
fn transition(t: f64) -> (i32, f64) {
    if t >= 1. {
        return (0, 1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let u = (lo + hi) / 2.;
        if 0.3 * u + 0.7 * u * u * u < t {
            lo = u
        } else {
            hi = u
        }
    }
    let v = 1. - lo;
    let offset = 24. * v * v * (0.3 + 0.7 * v);
    let fade = 1. - (1. - (t / 0.45).clamp(0., 1.)).powi(2);
    (offset.round() as i32, fade)
}
#[test]
fn upward_navigation() {
    assert_eq!(transition(0.), (24, 0.));
    assert_eq!(transition(1.), (0, 1.));
    assert_eq!(transition(0.45).1, 1.);
    for i in 1..=100 {
        let a = transition((i - 1) as f64 / 100.);
        let b = transition(i as f64 / 100.);
        assert!(a.0 >= b.0 && a.1 <= b.1);
    }
}
fn ease_out(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    1. - (1. - x).powi(3)
}
fn row_y(i: usize) -> i32 {
    134 + i as i32 * 46 + if i > 1 { 26 } else { 0 } + if i > 4 { 26 } else { 0 }
}
unsafe fn draw(c: Canvas, s: &mut Home, w: i32, h: i32) {
    s.buttons.clear();
    let expanded = expanded_width(w);
    let side = s.side_now(expanded);
    let x = side + 30;
    let full = w - x - 30;
    let label_alpha = ((side - 88) as f64 / (expanded - 88) as f64).clamp(0., 1.);
    c.fill(rect(0, 0, w + 2, h + 2), 0x202124, 0);
    c.fill(rect(0, 0, side, h + 2), 0x17181b, 0);

    let sidebar = SaveDC(c.0);
    IntersectClipRect(c.0, 0, 0, c.p(side - 9), c.p(h + 1));
    let logo = LoadImageW(
        GetModuleHandleW(null()),
        1 as *const u16,
        IMAGE_ICON,
        c.p(32),
        c.p(32),
        LR_SHARED,
    );
    DrawIconEx(
        c.0,
        c.p(17),
        c.p(21),
        logo,
        c.p(32),
        c.p(32),
        0,
        null_mut(),
        DI_NORMAL,
    );
    if side > 76 {
        c.label(
            rect(57, 13, expanded - 61, 48),
            "RustyMedia",
            16,
            WHITE,
            true,
            false,
        );
    }
    c.fade(rect(54, 13, side - 54, 48), 0x17181b, label_alpha);
    let boxr = rect(10, 76, side - 20, 37);
    if side > 76 || s.hover == 10 {
        c.fill(boxr, if s.hover == 10 { 0x323336 } else { 0x292b30 }, 12);
    }
    s.buttons.push((boxr, 10));
    if s.editing && side > 100 {
        c.fill(rect(19, 111, side - 38, 2), ORANGE, 2);
    }
    c.icon(18, 76, 32, 37, "\u{e721}", 15, MUTED);
    let query = if s.query.is_empty() && !s.editing {
        tr("Buscar").to_owned()
    } else {
        format!("{}{}", s.query, if s.editing { "│" } else { "" })
    };
    if side > 76 {
        c.label(
            rect(52, 76, (side - 95).max(0), 37),
            &query,
            14,
            if s.query.is_empty() { MUTED } else { WHITE },
            false,
            false,
        );
    }
    if !s.query.is_empty() && side > 104 {
        c.icon(side - 45, 76, 29, 37, "\u{e711}", 12, WHITE);
        s.buttons.push((rect(side - 45, 76, 29, 37), 11));
    }
    let pill_y = s.indicator();
    c.fill(rect(10, pill_y, side - 20, 40), 0x323336, 14);
    c.fill(rect(10, pill_y + 10, 4, 20), ORANGE, 4);
    for (i, id) in ORDER.into_iter().enumerate() {
        let y = row_y(i);
        let r = rect(10, y, side - 20, 40);
        if i == 2 || i == 5 {
            c.fill(rect(22, y - 17, side - 44, 1), 0x323337, 0);
        }
        let active = s.mode == id;
        if !active && s.hover == id as i32 {
            c.fill(r, 0x27282c, 14);
        }
        c.section_icon(15, y, id, active);
        if side > 76 {
            c.label(
                rect(59, y, expanded - 61, 40),
                tr(NAMES[id]),
                15,
                WHITE,
                active,
                false,
            );
        }
        if side < expanded {
            c.fade(
                rect(55, y, side - 71, 40),
                if active {
                    0x323336
                } else if s.hover == id as i32 {
                    0x27282c
                } else {
                    0x17181b
                },
                label_alpha,
            );
        }
        s.buttons.push((r, id as i32));
    }
    let toggle = rect(10, h - 63, side - 20, 40);
    if s.hover == 14 {
        c.fill(toggle, 0x303136, 12)
    }
    c.icon(
        15,
        h - 63,
        35,
        40,
        if s.collapsed { "\u{e76c}" } else { "\u{e76b}" },
        16,
        MUTED,
    );
    if side > 76 {
        c.label(
            rect(59, h - 63, expanded - 62, 40),
            tr("Contraer"),
            14,
            MUTED,
            false,
            false,
        );
    }
    c.fade(
        rect(55, h - 63, side - 71, 40),
        if s.hover == 14 { 0x303136 } else { 0x17181b },
        label_alpha,
    );
    s.buttons.push((toggle, 14));
    RestoreDC(c.0, sidebar);

    c.label(
        rect(x, 21, full - 172, 51),
        if s.query.is_empty() {
            tr(NAMES[s.mode])
        } else {
            tr("Resultados")
        },
        29,
        WHITE,
        true,
        false,
    );
    let browse = rect(w - 188, 29, 158, 38);
    c.fill(browse, if s.hover == 13 { 0xffb578 } else { ORANGE }, 14);
    c.icon(w - 179, 29, 32, 38, "\u{e838}", 17, 0x231a12);
    c.label(
        rect(w - 141, 29, 111, 38),
        tr("Abrir archivo"),
        15,
        0x231a12,
        true,
        false,
    );
    s.buttons.push((browse, 13));
    let (dy, opacity) = transition(s.progress());
    if s.mode == 5 {
        s.maxscroll = 0;
        settings_panel(&c, s, w, h, side, dy);
        c.fade(rect(x - 6, 76, full + 12, h - 76), 0x202124, opacity);
        return;
    }
    if !s.grid.indices.as_ref().is_some_and(|(mode, query, _)| *mode == s.mode && query == &s.query) {
        s.grid.indices = Some((s.mode, s.query.clone(), s.visible().into()));
    }
    let ids = s.grid.indices.as_ref().unwrap().2.clone();
    let count = ids.len();
    let head = if !s.loaded {
        "Cargando biblioteca…"
    } else if !s.query.is_empty() {
        "Coincidencias"
    } else if s.mode == 4 {
        "Abiertos con RustyMedia"
    } else if s.mode == 0 && s.recent > 0 {
        "Recientes y biblioteca"
    } else {
        "Biblioteca multimedia"
    };
    let ybar = 82 + dy;
    let count_txt = format!(
        "{count} {}",
        tr(if count == 1 { "archivo" } else { "archivos" })
    );
    c.label(
        rect(x, ybar, full - 230, 31),
        tr(head),
        17,
        WHITE,
        true,
        false,
    );
    c.label(
        rect(w - 267, ybar, 108, 31),
        &count_txt,
        13,
        MUTED,
        false,
        true,
    );
    s.draw_zoom(&c, w - 150, ybar);
    let y0 = 130 + dy;
    let end = h - 20;
    let (cols, cw, thumb_h, stride) = if s.side_start.is_some() {
        match s.frozen_grid {
            Some((cols, cw, thumb_h, stride)) => (cols, cw, thumb_h, stride),
            None => {
                let (cols, cw, thumb_h) = s.layout_grid(full, count as i32, end - 130);
                (cols, cw, thumb_h, s.grid.stride)
            }
        }
    } else {
        let (cols, cw, thumb_h) = s.layout_grid(full, count as i32, end - 130);
        (cols, cw, thumb_h, s.grid.stride)
    };
    // Resolve the pointer against this frame's rows even when only the wheel moves.
    if let Some((mx,my)) = s.grid.pointer {
        if mx >= x && my >= y0 && my < end {
            let (dx,dy) = (mx - x, my - y0 + s.scroll);
            let col = dx / (cw + 16);
            let index = dy / stride * cols + col;
            s.hover = if col < cols && dx % (cw + 16) < cw &&
                dy % stride < thumb_h + 51 && index < count as i32 { 100 + index } else { -1 };
        }
    }
    // Nominal (dy-free) viewport height keeps the plan stable during the
    // mode transition; it moves only with scroll, geometry or resize.
    s.sync_thumbs(&ids, cols, stride, (end - 130).max(1));
    let state = SaveDC(c.0);
    IntersectClipRect(c.0, c.p(x - 5), c.p(y0 - 4), c.p(w), c.p(end));
    if count == 0 {
        let center = x + full / 2;
        let cy = (y0 + end) / 2;
        c.fill(rect(center - 38, cy - 87, 76, 76), 0x37312e, 76);
        c.icon(center - 38, cy - 87, 76, 76, "\u{e8b7}", 35, ORANGE);
        c.label(
            rect(x, cy, full, 36),
            if !s.loaded {
                tr("Preparando la biblioteca")
            } else if !s.query.is_empty() {
                tr("Sin coincidencias")
            } else {
                tr("Abre tu primer archivo")
            },
            22,
            WHITE,
            true,
            true,
        );
        c.label(
            rect(x, cy + 40, full, 27),
            tr("Arrastra archivos aquí o usa Ctrl + O"),
            15,
            MUTED,
            false,
            true,
        );
    }
    let start = ((s.scroll / stride) * cols).max(0) as usize;
    for (i, &id) in ids.iter().enumerate().skip(start) {
        let left = x + (i as i32 % cols) * (cw + 16);
        let y = y0 + i as i32 / cols * stride - s.scroll;
        if y >= end {
            break;
        }
        if y + stride < y0 {
            continue;
        }
        let p = &s.items[id];
        let hover = s.hover == 100 + i as i32;
        let selected = i == s.selected;
        let area = rect(c.p(left - 5), c.p(y - 4), c.p(cw + 10), c.p(thumb_h + 56));
        if RectVisible(c.0, &area) != 0 {
            let b = s.thumbs.get(p).copied().unwrap_or(0);
            s.grid.cards.paint(&c, area, p, id, b, cw, thumb_h, hover, selected);
        }
        s.buttons.push((
            RECT {
                left,
                top: y.max(y0),
                right: left + cw,
                bottom: (y + thumb_h + 51).min(end),
            },
            100 + i as i32,
        ));
    }
    RestoreDC(c.0, state);
    if s.side_start.is_some() {
        // Prepare the destination layout over several refreshes, without
        // blocking the last frame on resampling an entire screen of thumbnails.
        let next_side = if s.collapsed { 64 } else { expanded };
        let (n, width, height) = grid::geometry(w - next_side - 60, s.grid.target);
        let pitch = height + 65;
        let limit = (((count as i32 + n - 1) / n) * pitch - (end - 130) + 6).max(0);
        let offset = s.scroll.min(limit);
        let first = ((offset / pitch) * n) as usize;
        let last = (((offset + end - 130 + pitch - 1) / pitch) * n) as usize;
        let area = rect(0,0,c.p(width+10),c.p(height+56));
        let target = Canvas(null_mut(),c.1);
        let start = std::time::Instant::now();
        let budget = std::time::Duration::from_micros((s.anim_interval as u64 * 210).min(3800));
        for (i,&id) in ids.iter().enumerate().take(last).skip(first) {
            let p = &s.items[id];
            let Some(&b) = s.thumbs.get(p) else { continue };
            if !s.grid.cards.contains(id, width, c.1, b, i == s.selected) {
                s.grid.cards.paint(&target, area, p, id, b, width, height, false, i == s.selected);
                if start.elapsed() >= budget { break; }
            }
        }
    }
    c.fade(rect(x - 6, 76, full + 12, h - 76), 0x202124, opacity);
    if s.maxscroll > 0 {
        let track = end - 130;
        let sh = (track * track / (track + s.maxscroll)).max(26);
        c.fill(
            rect(w - 10, 130 + (track - sh) * s.scroll / s.maxscroll, 4, sh),
            0x74757b,
            4,
        );
    }
}
unsafe fn settings_panel(c: &Canvas, s: &mut Home, w: i32, h: i32, side: i32, dy: i32) {
    let x = side + 30;
    let full = w - x - 30;
    c.label(
        rect(x, 82 + dy, full - 105, 31),
        tr("Carpetas de cada sección"),
        19,
        tone(WHITE),
        true,
        false,
    );
    c.label(
        rect(x, 112 + dy, full, 24),
        tr("Elige dónde busca RustyMedia los vídeos, la música y las imágenes."),
        13,
        tone(MUTED),
        false,
        false,
    );
    for i in 0..3 {
        let kind = i + 1;
        let y = 150 + dy + i as i32 * 86;
        c.fill(rect(x, y, full, 72), tone(0x292b30), 14);
        c.section_icon(x + 10, y + 16, kind, false);
        c.label(
            rect(x + 64, y + 10, 220, 26),
            tr(NAMES[kind]),
            15,
            tone(WHITE),
            true,
            false,
        );
        let path = if s.folders[i].as_os_str().is_empty() {
            tr("(sin carpeta disponible)").to_owned()
        } else {
            s.folders[i].to_string_lossy().into_owned()
        };
        c.label(
            rect(x + 64, y + 38, (full - 396).max(80), 24),
            &path,
            13,
            tone(MUTED),
            false,
            false,
        );
        let change = rect(w - 330, y + 18, 132, 36);
        let change_id = 20 + (i as i32) * 2;
        c.fill(
            change,
            if s.hover == change_id {
                tone(0xffb578)
            } else {
                tone(ORANGE)
            },
            10,
        );
        c.label(change, tr("Cambiar…"), 14, 0x231a12, true, true);
        s.buttons.push((change, change_id));
        let reset = rect(w - 186, y + 18, 132, 36);
        let reset_id = change_id + 1;
        let custom = s.custom[i].is_some();
        c.fill(
            reset,
            tone(if s.hover == reset_id {
                0x393a40
            } else {
                0x323336
            }),
            10,
        );
        c.label(
            reset,
            tr("Restablecer"),
            14,
            tone(if custom { WHITE } else { MUTED }),
            false,
            true,
        );
        if custom {
            s.buttons.push((reset, reset_id));
        }
    }
    let ly = (420 + dy).min(h - 72);
    c.fill(rect(x, ly, full, 62), 0x292b30, 16);
    c.icon(x + 10, ly + 10, 35, 40, "\u{e774}", 18, WHITE);
    c.label(
        rect(x + 64, ly, full - 306, 62),
        tr("Idioma"),
        15,
        WHITE,
        true,
        false,
    );
    let sel = rect(w - 265, ly + 12, 211, 38);
    c.fill(sel, if s.hover == 26 { 0x393a40 } else { 0x323336 }, 14);
    c.label(
        rect(sel.left + 14, sel.top, 165, 38),
        tr(lang::LANGS[lang::selected()]),
        14,
        WHITE,
        false,
        false,
    );
    c.icon(sel.right - 36, sel.top, 30, 38, "\u{e70d}", 12, MUTED);
    s.buttons.push((sel, 26));
    let dfl = ly + 76;
    c.fill(rect(x, dfl, full, 62), 0x292b30, 16);
    c.icon(x + 10, dfl + 10, 35, 40, "\u{e713}", 18, WHITE);
    c.label(
        rect(x + 64, dfl, full - 306, 62),
        tr("Aplicaciones predeterminadas de Windows"),
        15,
        WHITE,
        true,
        false,
    );
    let defaults = rect(w - 265, dfl + 12, 211, 38);
    c.fill(
        defaults,
        if s.hover == 27 {
            tone(0xffb578)
        } else {
            tone(ORANGE)
        },
        14,
    );
    c.label(defaults, tr("Abrir…"), 14, 0x231a12, true, true);
    s.buttons.push((defaults, 27));
    let drow = ly + 152;
    c.fill(rect(x, drow, full, 62), 0x292b30, 16);
    c.icon(x + 10, drow + 10, 35, 40, "\u{e838}", 18, WHITE);
    c.label(
        rect(x + 64, drow, full - 306, 62),
        tr("Selector de archivos y carpetas"),
        15,
        WHITE,
        true,
        false,
    );
    let dsel = rect(w - 265, drow + 12, 211, 38);
    c.fill(
        dsel,
        if s.hover == 28 { 0x393a40 } else { 0x323336 },
        14,
    );
    c.label(
        rect(dsel.left + 14, dsel.top, 165, 38),
        tr(match s.dialog_mode {
            1 => "Windows",
            2 => "Clásico",
            _ => "Automático",
        }),
        14,
        WHITE,
        false,
        false,
    );
    c.icon(dsel.right - 36, dsel.top, 30, 38, "\u{e70d}", 12, MUTED);
    s.buttons.push((dsel, 28));
}
impl Canvas {
    unsafe fn section_icon(&self, x: i32, y: i32, id: usize, active: bool) {
        self.icon(
            x,
            y,
            35,
            40,
            ICONS[id],
            18,
            if active { ORANGE } else { WHITE },
        )
    }
}
mod canvas;

#[test]
#[ignore = "local library paint benchmark"]
fn measure_library_frames() {
    unsafe {
        let mut s = Home::new();
        let screen = canvas::Buffer::new(1920, 1080).unwrap();
        let bmp = CreateBitmap(256, 180, 1, 32, null());
        assert!(!bmp.is_null());
        for i in 0..2500 {
            let path = PathBuf::from(format!("C:\\Photos\\Sample {i}.png"));
            s.thumbs.insert(path.clone(), bmp as isize);
            s.items.push(path);
        }
        s.loaded = true;
        s.mode = 3;
        s.folders[2] = PathBuf::from("C:\\Photos");
        let mut frames = Vec::new();
        for i in 0..42 {
            s.scroll = i * 9;
            s.hover = 102 + i % 6;
            let start = std::time::Instant::now();
            draw(Canvas(screen.dc, 120), &mut s, 1536, 864);
            GdiFlush();
            if i >= 6 { frames.push(start.elapsed().as_micros()); }
        }
        frames.sort_unstable();
        eprintln!("Paint grid: {} buttons, median {} us, p95 {} us", s.buttons.len(), frames[18], frames[34]);
        assert!(s.buttons.iter().any(|(_, id)| *id >= 100));
        // The window eviction above never deletes this shared fake handle;
        // detach it without deleting and purge its derivatives, then delete once.
        canvas::purge_handle(bmp as isize);
        s.grid.cards.purge_source(bmp as isize);
        s.thumbs.clear();
        DeleteObject(bmp);
    }
}

#[test]
fn thumb_window_sync_is_bounded() {
    unsafe {
        let mut s = Home::new();
        s.items = (0..1500)
            .map(|i| PathBuf::from(format!(r"C:\Photos\Sample {i}.png")))
            .collect();
        s.loaded = true;
        let ids: std::rc::Rc<[usize]> = (0..1500).collect();
        // First sync queues exactly the visible-plus-preload window.
        s.scroll = 1820;
        s.sync_thumbs(&ids, 4, 182, 364);
        let plan = grid::thumb_plan(1820, 182, 364, 4, 1500);
        assert!(s.thumbs.is_empty());
        assert_eq!(s.thumb_pending.len(), plan.want_end - plan.want_start);
        // Simulate completed (zero) thumbnails everywhere, then jump far:
        // retention must collapse to the new window, never the library.
        for p in &s.items {
            s.thumbs.insert(p.clone(), 0);
        }
        let far = grid::thumb_plan(182 * 100, 182, 364, 4, 1500);
        for &i in &ids[far.want_start..far.want_end] {
            s.thumbs.remove(&s.items[i]);
        }
        let gen = s.thumb_gen;
        s.scroll = 182 * 100;
        s.sync_thumbs(&ids, 4, 182, 364);
        let plan = grid::thumb_plan(182 * 100, 182, 364, 4, 1500);
        assert_ne!(s.thumb_gen, gen);
        assert_eq!(
            s.thumbs.len(),
            (plan.retain_end - plan.retain_start) - (plan.want_end - plan.want_start)
        );
        assert!(s.thumbs.len() <= grid::MAX_RETAINED_THUMBS);
        assert_eq!(
            s.thumb_pending.len(),
            plan.want_end - plan.want_start
        );
        let want: HashSet<PathBuf> =
            ids[plan.want_start..plan.want_end].iter().map(|&i| s.items[i].clone()).collect();
        assert!(s.thumb_pending.iter().all(|p| want.contains(p)));
        // An unchanged plan (e.g. hover-only frames) cancels and queues nothing.
        let gen = s.thumb_gen;
        s.sync_thumbs(&ids, 4, 182, 364);
        assert_eq!(s.thumb_gen, gen);
    }
}

#[test]
fn search_requires_click() {
    let mut s = Home::new();
    s.collapsed = false;
    s.scroll = 75;
    assert!(!s.edit_search('X'));
    assert!(s.query.is_empty());
    assert_eq!(s.scroll, 75);
    s.editing = true;
    assert!(s.edit_search('ñ'));
    assert_eq!(s.scroll, 0);
    assert!(s.edit_search('a'));
    assert!(s.edit_search('\u{8}'));
    assert_eq!(s.query, "ñ");
    s.editing = false;
    assert!(!s.edit_search('\u{8}'));
    assert!(!s.edit_search('b'));
    assert_eq!(s.query, "ñ");
}
