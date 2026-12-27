#![windows_subsystem = "windows"]
use std::ffi::c_void;
use std::{
    env, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, process::Command,
    ptr::null_mut,
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::{GetProcAddress, LoadLibraryW}},
        UI::{
            Controls::Dialogs::*,
            HiDpi::*,
            Shell::{FOLDERID_Videos, SHCreateItemFromParsingName, SHGetKnownFolderPath},
            WindowsAndMessaging::*,
        },
    },
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

mod home;
mod lang;
use lang::tr;
#[repr(C)]
struct FilterSpec {
    name: *const u16,
    spec: *const u16,
}
#[repr(C)]
struct DialogVtbl {
    _query: usize,
    _addref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    show: unsafe extern "system" fn(*mut c_void, HWND) -> i32,
    set_file_types: unsafe extern "system" fn(*mut c_void, u32, *const FilterSpec) -> i32,
    set_file_type_index: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    _get_file_type_index: usize,
    _advise: usize,
    _unadvise: usize,
    set_options: unsafe extern "system" fn(*mut c_void, u32) -> i32,
    get_options: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32,
    set_default_folder: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
    set_folder: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
    _get_folder: usize,
    _get_current_selection: usize,
    _set_file_name: usize,
    _get_file_name: usize,
    set_title: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    set_ok_label: unsafe extern "system" fn(*mut c_void, *const u16) -> i32,
    _set_file_name_label: usize,
    get_result: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    _add_place: usize,
    _set_default_extension: usize,
    _close: usize,
    _set_client_guid: usize,
    _clear_client_data: usize,
    _set_filter: usize,
    _get_results: usize,
    _get_selected_items: usize,
}
#[repr(C)]
struct ShellItemVtbl {
    _query: usize,
    _addref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    _bind: usize,
    _parent: usize,
    get_display_name: unsafe extern "system" fn(*mut c_void, i32, *mut *const u16) -> i32,
}
unsafe fn release_obj(p: *mut c_void) {
    if !p.is_null() {
        let vt = &**(p as *mut *mut ShellItemVtbl);
        (vt.release)(p);
    }
}
unsafe fn shell_item(path: &std::path::Path) -> *mut c_void {
    let iid = GUID::from_u128(0x43826d1e_e718_42ee_bc55_a1e261c37bfe);
    let mut item = null_mut();
    let w = wide(&path.to_string_lossy());
    if SHCreateItemFromParsingName(w.as_ptr(), null_mut(), &iid, &mut item) >= 0 {
        item
    } else {
        null_mut()
    }
}
unsafe fn shell_item_path(item: *mut c_void) -> Option<PathBuf> {
    if item.is_null() {
        return None;
    }
    let vt = &**(item as *mut *mut ShellItemVtbl);
    let mut pw: *const u16 = null_mut();
    // SIGDN_FILESYSPATH
    if (vt.get_display_name)(item, 0x80058000u32 as i32, &mut pw) < 0 || pw.is_null() {
        return None;
    }
    let mut n = 0;
    while *pw.add(n) != 0 {
        n += 1;
    }
    let p = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(pw, n)));
    CoTaskMemFree(pw.cast());
    Some(p)
}
/// Diálogo estándar de Windows vía IFileOpenDialog: si RustyFiles tiene registrado su
/// reemplazo, lo abre él; si no, el de Windows. Err(()) solo si el COM no se pudo crear.
fn dialog_path() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join(r"RustyMedia\dialog.txt")
}
/// 0 = Automático (RustyFiles si está registrado), 1 = siempre Windows, 2 = clásico.
pub(crate) fn dialog_mode() -> u8 {
    match std::fs::read_to_string(dialog_path())
        .unwrap_or_default()
        .trim()
    {
        "windows" => 1,
        "classic" | "clasico" => 2,
        _ => 0,
    }
}
pub(crate) fn save_dialog_mode(mode: u8) {
    let name = match mode {
        1 => "windows",
        2 => "classic",
        _ => "auto",
    };
    if let Some(parent) = dialog_path().parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(dialog_path(), name);
}
#[repr(C)]
struct ClassFactoryVtbl {
    _query: usize,
    _addref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    create: unsafe extern "system" fn(*mut c_void, *mut c_void, *const GUID, *mut *mut c_void) -> i32,
    _lock: usize,
}
unsafe fn create_file_dialog(windows_only: bool) -> Result<*mut c_void, ()> {
    let clsid = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
    let iid = GUID::from_u128(0xd57c7288_d4ad_4768_be02_9d969532d960);
    let mut dlg: *mut c_void = null_mut();
    if windows_only {
        // Directamente desde comdlg32 del sistema, sin pasar por el reemplazo registrado.
        let path = wide(r"C:\Windows\System32\comdlg32.dll");
        let lib = LoadLibraryW(path.as_ptr());
        if lib.is_null() {
            return Err(());
        }
        let Some(proc_addr) = GetProcAddress(lib, b"DllGetClassObject\0".as_ptr()) else {
            return Err(());
        };
        let get_class_object: unsafe extern "system" fn(
            *const GUID,
            *const GUID,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(proc_addr);
        let cf_iid = GUID::from_u128(0x00000001_0000_0000_c000_000000000046);
        let mut cf: *mut c_void = null_mut();
        if get_class_object(&clsid, &cf_iid, &mut cf) < 0 || cf.is_null() {
            return Err(());
        }
        let vt = &**(cf as *mut *mut ClassFactoryVtbl);
        let hr = (vt.create)(cf, null_mut(), &iid, &mut dlg);
        (vt.release)(cf);
        if hr < 0 || dlg.is_null() {
            return Err(());
        }
    } else if CoCreateInstance(&clsid, null_mut(), 1, &iid, &mut dlg) < 0 || dlg.is_null() {
        return Err(());
    }
    Ok(dlg)
}
pub(crate) unsafe fn com_pick(
    owner: HWND,
    title: &str,
    ok_label: Option<&str>,
    options: u32,
    filters: &[(String, String)],
    initial: Option<&std::path::Path>,
    windows_only: bool,
) -> Result<Option<PathBuf>, ()> {
    let dlg = create_file_dialog(windows_only)?;
    let vt = &**(dlg as *mut *mut DialogVtbl);
    let title_w = wide(title);
    (vt.set_title)(dlg, title_w.as_ptr());
    if let Some(ok) = ok_label {
        let w = wide(ok);
        (vt.set_ok_label)(dlg, w.as_ptr());
    }
    let mut opts = 0u32;
    (vt.get_options)(dlg, &mut opts);
    (vt.set_options)(dlg, opts | options);
    let pairs: Vec<(Vec<u16>, Vec<u16>)> =
        filters.iter().map(|(n, s)| (wide(n), wide(s))).collect();
    let specs: Vec<FilterSpec> = pairs
        .iter()
        .map(|(n, s)| FilterSpec {
            name: n.as_ptr(),
            spec: s.as_ptr(),
        })
        .collect();
    if !specs.is_empty() {
        (vt.set_file_types)(dlg, specs.len() as u32, specs.as_ptr());
        (vt.set_file_type_index)(dlg, 1);
    }
    if let Some(init) = initial {
        let it = shell_item(init);
        if !it.is_null() {
            (vt.set_folder)(dlg, it);
            (vt.set_default_folder)(dlg, it);
            release_obj(it);
        }
    }
    if (vt.show)(dlg, owner) < 0 {
        release_obj(dlg);
        return Ok(None);
    }
    let mut item = null_mut();
    let path = if (vt.get_result)(dlg, &mut item) >= 0 {
        let p = shell_item_path(item);
        release_obj(item);
        p
    } else {
        None
    };
    release_obj(dlg);
    Ok(path)
}
pub(crate) unsafe fn pick_folder_dialog(
    owner: HWND,
    title: &str,
    current: &std::path::Path,
) -> Result<Option<PathBuf>, ()> {
    // FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM
    com_pick(
        owner,
        title,
        Some(tr("Seleccionar carpeta")),
        32 | 64,
        &[],
        Some(current),
        false,
    )
}
pub(crate) unsafe fn pick_folder_dialog_windows(
    owner: HWND,
    title: &str,
    current: &std::path::Path,
) -> Result<Option<PathBuf>, ()> {
    com_pick(
        owner,
        title,
        Some(tr("Seleccionar carpeta")),
        32 | 64,
        &[],
        Some(current),
        true,
    )
}
fn known_folder_videos() -> Option<PathBuf> {
    unsafe {
        let mut p: *mut u16 = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Videos, 0, null_mut(), &mut p) < 0 || p.is_null() {
            return None;
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        let path = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(p, n)));
        CoTaskMemFree(p.cast());
        Some(path)
    }
}
fn select(owner: HWND) -> Option<PathBuf> {
    let groups: Vec<_> = include_str!("../formats.txt")
        .lines()
        .map(|line| {
            line.split_once('=')
                .unwrap()
                .1
                .split_whitespace()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>()
                .join(";")
        })
        .collect();
    let filters = vec![
        (
            tr("Imágenes, vídeos y música").to_string(),
            groups.join(";"),
        ),
        (tr("Vídeos").to_string(), groups[0].clone()),
        ("Audio".to_string(), groups[1].clone()),
        (tr("Imágenes").to_string(), groups[2].clone()),
        (tr("Todos los archivos").to_string(), "*.*".to_string()),
    ];
    let initial = known_folder_videos();
    // FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_FILEMUSTEXIST
    match dialog_mode() {
        2 => select_fallback(owner),
        mode => match unsafe {
            com_pick(
                owner,
                tr("RustyMedia · Abrir"),
                None,
                64 | 2048 | 4096,
                &filters,
                initial.as_deref(),
                mode == 1,
            )
        } {
            Ok(p) => p,
            Err(_) => select_fallback(owner),
        },
    }
}
fn select_fallback(owner: HWND) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let title = wide(tr("RustyMedia · Abrir"));
    let groups: Vec<_> = include_str!("../formats.txt")
        .lines()
        .map(|line| {
            line.split_once('=')
                .unwrap()
                .1
                .split_whitespace()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>()
                .join(";")
        })
        .collect();
    let filters = wide(&format!(
        "{}\0{}\0{}\0{}\0Audio\0{}\0{}\0{}\0{}\0*.*\0",
        tr("Imágenes, vídeos y música"),
        groups.join(";"),
        tr("Vídeos"),
        groups[0],
        groups[1],
        tr("Imágenes"),
        groups[2],
        tr("Todos los archivos")
    ));
    unsafe {
        let _ = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.hwndOwner = owner;
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.lpstrFile = buf.as_mut_ptr();
        dialog.nMaxFile = buf.len() as u32;
        dialog.lpstrFilter = filters.as_ptr();
        dialog.nFilterIndex = 1;
        dialog.lpstrTitle = title.as_ptr();
        dialog.Flags = OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    Some(PathBuf::from(OsString::from_wide(
        &buf[..buf.iter().position(|n| *n == 0)?],
    )))
}

// Each file is displayed by this executable, even when opened from the library.
fn open_one(input: PathBuf, _index: usize) -> Result<(), &'static str> {
    let path = std::path::absolute(input).map_err(|_| "La ruta no es válida.")?;
    if !path.is_file() {
        return Err("No se encuentra el archivo o no está disponible.");
    }
    let app = env::current_exe().map_err(|_| "No se pudo localizar RustyMedia.")?;
    let child = Command::new(&app)
        .current_dir(app.parent().unwrap())
        .arg(&path)
        .spawn()
        .map_err(|_| "No se pudo abrir otra ventana de RustyMedia.")?;
    unsafe {
        AllowSetForegroundWindow(child.id());
    }
    Ok(())
}

fn run() -> Result<(), &'static str> {
    let mut files = env::args_os().skip(1).map(PathBuf::from);
    let Some(first) = files.next() else {
        return home::show();
    };
    let first = std::path::absolute(first).map_err(|_| "La ruta no es válida.")?;
    for (index, file) in files.enumerate() {
        if let Err(e) = open_one(file, index) {
            unsafe {
                MessageBoxW(
                    null_mut(),
                    wide(tr(e)).as_ptr(),
                    wide("RustyMedia").as_ptr(),
                    MB_ICONERROR,
                );
            }
        }
    }
    if !first.is_file() {
        return Err("El archivo no está disponible.");
    }
    home::viewer::show(first)
}
fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    if let Err(msg) = run() {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide(tr(msg)).as_ptr(),
                wide("RustyMedia").as_ptr(),
                MB_ICONERROR | MB_OK,
            );
        }
        std::process::exit(1);
    }
}
