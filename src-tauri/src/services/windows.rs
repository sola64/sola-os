//! Fenêtres ouvertes (portage de WindowList.cs) : celles qu'afficherait la barre des tâches Windows.
//! Sert au Dock : point sous les applis ouvertes, clic = activer / réduire, menu = fermer.
//! Aussi : nom lisible d'une appli (« Description du fichier ») et icône en cache.

use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use crate::config;

pub const EVENT: &str = "sola://windows";

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WinInfo {
    /// Handle de fenêtre, en texte (les entiers 64 bits ne passent pas tels quels en JS).
    pub hwnd: String,
    pub title: String,
    pub exe: String,
    pub minimized: bool,
    pub foreground: bool,
}

#[derive(Default)]
pub struct WindowsService {
    pub list: Mutex<Vec<WinInfo>>,
    names: Mutex<HashMap<String, String>>,
}

pub fn start(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let mut last: Vec<WinInfo> = Vec::new();
        loop {
            let now = enumerate();
            if now != last {
                *app.state::<WindowsService>().list.lock().unwrap() = now.clone();
                let _ = app.emit(EVENT, &now);
                last = now;
            }
            std::thread::sleep(Duration::from_millis(600));
        }
    });
}

fn parse_hwnd(s: &str) -> Option<isize> {
    s.parse::<isize>().ok().filter(|v| *v != 0)
}

// ---------------------------------------------------------------- Windows

#[cfg(windows)]
mod win {
    use super::WinInfo;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_LWIN, VK_MENU};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow, GWL_EXSTYLE,
        GW_OWNER, SW_MINIMIZE, SW_RESTORE, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    /// Les applis « modernes » (Paramètres, Calculatrice, Photos…) sont hébergées par
    /// ApplicationFrameHost.exe : la vraie appli est la fenêtre enfant Windows.UI.Core.CoreWindow.
    /// Réduite, Windows la détache : on se souvient de la dernière vue pour ce cadre.
    pub fn real_exe(hwnd: HWND, exe: String) -> String {
        use std::collections::HashMap;
        use std::sync::Mutex;
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
        static SEEN: Mutex<Option<HashMap<isize, String>>> = Mutex::new(None);
        if !exe.to_lowercase().ends_with("applicationframehost.exe") {
            return exe;
        }
        let key = hwnd.0 as isize;
        let child = unsafe { FindWindowExW(Some(hwnd), None, w!("Windows.UI.Core.CoreWindow"), None) }.ok();
        if let Some(c) = child {
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(c, Some(&mut pid)) };
            if let Some(real) = exe_of(pid) {
                let mut g = SEEN.lock().unwrap();
                let map = g.get_or_insert_with(HashMap::new);
                if map.len() > 200 {
                    map.clear();
                }
                map.insert(key, real.clone());
                return real;
            }
        }
        SEEN.lock().unwrap().as_ref().and_then(|m| m.get(&key).cloned()).unwrap_or(exe)
    }

    pub fn exe_of(pid: u32) -> Option<String> {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
            let _ = CloseHandle(h);
            ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    pub fn enumerate() -> Vec<WinInfo> {
        struct Ctx {
            out: Vec<WinInfo>,
            fg: isize,
            me: u32,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp.0 as *mut Ctx);
            if !IsWindowVisible(hwnd).as_bool() {
                return true.into();
            }
            if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
                return true.into();
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
                return true.into();
            }
            // Fenêtres « fantômes » des applis Windows, cachées par le système.
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4).is_ok() && cloaked != 0 {
                return true.into();
            }
            let len = GetWindowTextLengthW(hwnd);
            if len == 0 {
                return true.into();
            }
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(hwnd, &mut buf);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == ctx.me {
                return true.into();
            }
            let Some(exe) = exe_of(pid) else { return true.into() };
            let exe = real_exe(hwnd, exe);
            let file = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
            if file == "textinputhost.exe" || file == "applicationframehost.exe" && n == 0 {
                return true.into();
            }
            ctx.out.push(WinInfo {
                hwnd: (hwnd.0 as isize).to_string(),
                title: String::from_utf16_lossy(&buf[..n as usize]),
                exe,
                minimized: IsIconic(hwnd).as_bool(),
                foreground: hwnd.0 as isize == ctx.fg,
            });
            true.into()
        }
        let mut ctx = Ctx { out: Vec::new(), fg: unsafe { GetForegroundWindow().0 as isize }, me: std::process::id() };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
        }
        ctx.out
    }

    pub fn activate(h: isize) {
        unsafe {
            let hwnd = HWND(h as _);
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            // Windows refuse le premier plan à une appli qui ne l'a pas : un appui sur Alt
            // (sans effet visible) débloque la règle, comme le fait Alt+Tab.
            keybd_event(VK_MENU.0 as u8, 0, Default::default(), 0);
            keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
            let _ = SetForegroundWindow(hwnd);
        }
    }

    pub fn minimize(h: isize) {
        unsafe {
            let _ = ShowWindow(HWND(h as _), SW_MINIMIZE);
        }
    }

    pub fn close(h: isize) {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    pub fn is_foreground(h: isize) -> bool {
        unsafe { GetForegroundWindow().0 as isize == h }
    }

    pub fn is_minimized(h: isize) -> bool {
        unsafe { IsIconic(HWND(h as _)).as_bool() }
    }

    /// Ouvre le menu Démarrer (touche Windows).
    pub fn start_menu() {
        press_win(0);
    }

    /// Touche Windows (+ une lettre) : Win+A réglages rapides, Win+N notifications, Win+D bureau…
    pub fn press_win(key: u8) {
        unsafe {
            keybd_event(VK_LWIN.0 as u8, 0, Default::default(), 0);
            if key != 0 {
                keybd_event(key, 0, Default::default(), 0);
                keybd_event(key, 0, KEYEVENTF_KEYUP, 0);
            }
            keybd_event(VK_LWIN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        }
    }

    /// « Description du fichier » de l'exe (ex. « Google Chrome »), sinon None.
    pub fn file_description(exe: &str) -> Option<String> {
        use windows::core::{w, HSTRING};
        use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
        unsafe {
            let path = HSTRING::from(exe);
            let size = GetFileVersionInfoSizeW(&path, None);
            if size == 0 {
                return None;
            }
            let mut data = vec![0u8; size as usize];
            GetFileVersionInfoW(&path, None, size, data.as_mut_ptr() as *mut _).ok()?;
            // Première langue/page de code déclarée.
            let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut len = 0u32;
            if !VerQueryValueW(data.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
                return None;
            }
            let lang = *(ptr as *const u16);
            let cp = *(ptr as *const u16).add(1);
            let key = HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"));
            if !VerQueryValueW(data.as_ptr() as *const _, &key, &mut ptr, &mut len).as_bool() || len == 0 {
                return None;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len as usize));
            let s = s.trim_end_matches('\0').trim().to_string();
            (!s.is_empty() && s.len() <= 40).then_some(s)
        }
    }
}

#[cfg(windows)]
pub fn enumerate() -> Vec<WinInfo> {
    win::enumerate()
}
#[cfg(not(windows))]
pub fn enumerate() -> Vec<WinInfo> {
    Vec::new()
}

/// Clic sur une appli du Dock : active sa fenêtre ; si elle est déjà au premier plan, la réduit.
pub fn toggle(hwnd: &str) {
    #[cfg(windows)]
    if let Some(h) = parse_hwnd(hwnd) {
        if win::is_foreground(h) && !win::is_minimized(h) {
            crate::modules::genie::presnap(h);
            win::minimize(h);
        } else {
            win::activate(h);
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn activate(hwnd: &str) {
    #[cfg(windows)]
    if let Some(h) = parse_hwnd(hwnd) {
        win::activate(h);
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn minimize(hwnd: &str) {
    #[cfg(windows)]
    if let Some(h) = parse_hwnd(hwnd) {
        win::minimize(h);
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Chemin de l'exe d'un processus.
pub fn exe_of_pid(pid: u32) -> Option<String> {
    #[cfg(windows)]
    return win::exe_of(pid);
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

pub fn close(hwnd: &str) {
    #[cfg(windows)]
    if let Some(h) = parse_hwnd(hwnd) {
        win::close(h);
    }
    #[cfg(not(windows))]
    let _ = hwnd;
}

pub fn start_menu() {
    #[cfg(windows)]
    win::start_menu();
}

/// Corbeille : identifiant shell (sert aussi à extraire son icône).
pub const RECYCLE_BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// Actions de la barre Windows, reprises par le Dock quand il la remplace.
pub fn shell_action(name: &str) -> Result<(), String> {
    #[cfg(windows)]
    match name {
        "quick" => win::press_win(b'A'),         // son, Wi-Fi, Bluetooth, batterie
        "notifications" => win::press_win(b'N'), // notifications + calendrier
        "desktop" => win::press_win(b'D'),       // afficher le bureau
        "search" => win::press_win(b'S'),        // recherche Windows
        "taskview" => win::press_win(0x09),        // Vue des tâches (Win+Tab)
        "trash" => {
            std::process::Command::new("explorer").arg(format!("shell:{RECYCLE_BIN}")).spawn().map_err(|e| e.to_string())?;
        }
        _ => return Err(format!("action inconnue : {name}")),
    }
    #[cfg(not(windows))]
    let _ = name;
    Ok(())
}

/// Nom lisible d'une appli à partir de son exe (mis en cache).
pub fn app_name(app: &AppHandle, exe: &str) -> String {
    let svc = app.state::<WindowsService>();
    if let Some(n) = svc.names.lock().unwrap().get(exe) {
        return n.clone();
    }
    #[cfg(windows)]
    let desc = win::file_description(exe);
    #[cfg(not(windows))]
    let desc: Option<String> = None;
    let name = desc.unwrap_or_else(|| {
        let stem = Path::new(exe).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut c = stem.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    });
    svc.names.lock().unwrap().insert(exe.to_string(), name.clone());
    name
}

static ICON_OWNER: std::sync::Mutex<std::collections::BTreeMap<String, String>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Clé d'icône de thème d'une appli : nom de l'exe (« discord »), ou de l'appli moderne
/// (« shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App » → « windowscalculator »).
fn icon_key_of(path: &str) -> String {
    if let Some(id) = path.split("AppsFolder\\").nth(1) {
        let id = id.split(['_', '!']).next().unwrap_or(id);
        return crate::themes::icon_key(id.rsplit('.').next().unwrap_or(id));
    }
    crate::themes::icon_key(&Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
}

/// Icône fournie par le thème actif pour ce fichier d'icône en cache, s'il y en a une.
pub fn themed_icon(app: &AppHandle, cached: &str) -> Option<PathBuf> {
    let key = ICON_OWNER.lock().unwrap().get(&cached.to_lowercase()).cloned()?;
    crate::themes::theme_icon(app, &key)
}

/// Icône d'un exe/raccourci en cache (PNG dans le dossier de Sola). Extraite au premier appel.
pub fn app_icon(app: &AppHandle, path: &str) -> Option<String> {
    let mut h: u64 = 1469598103934665603;
    for b in path.to_lowercase().bytes() {
        h = (h ^ b as u64).wrapping_mul(1099511628211);
    }
    let dir = config::config_dir(app).join("icons");
    let _ = std::fs::create_dir_all(&dir);
    let file: PathBuf = dir.join(format!("app-{h:016x}.png"));
    // Pour les icônes d'un thème : quelle appli se cache derrière ce fichier.
    ICON_OWNER.lock().unwrap().insert(file.to_string_lossy().to_lowercase(), icon_key_of(path));
    if file.exists() {
        return Some(file.to_string_lossy().to_string());
    }
    let png = super::favorites::extract_icon(Path::new(path), 96)?;
    std::fs::write(&file, png).ok()?;
    Some(file.to_string_lossy().to_string())
}

/// Exe de l'appli d'une fenêtre (la vraie appli pour Paramètres, Calculatrice… au lieu d'ApplicationFrameHost).
pub fn exe_of_window(hwnd: isize, pid: u32) -> Option<String> {
    #[cfg(windows)]
    return win::exe_of(pid).map(|e| win::real_exe(windows::Win32::Foundation::HWND(hwnd as _), e));
    #[cfg(not(windows))]
    {
        let _ = (hwnd, pid);
        None
    }
}
