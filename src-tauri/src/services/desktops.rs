//! Bureaux de Windows (Win+Ctrl+→), montrés en haut de Mission Control comme les Spaces du Mac.
//!
//! La liste et le bureau actuel viennent du registre (tenu à jour par l'Explorateur) ; les fenêtres de
//! chaque bureau, de l'API publique IVirtualDesktopManager. Changer, ajouter ou supprimer un bureau
//! passe par les raccourcis de Windows (Win+Ctrl+←/→, Win+Ctrl+D, Win+Ctrl+F4) : l'API qui le ferait
//! directement n'est pas publique et change à chaque version de Windows.

use serde::Serialize;
use std::time::Duration;
use tauri::AppHandle;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

/// Fenêtre d'un bureau, en fractions de l'écran (0 à 1), de l'arrière vers l'avant.
#[derive(Serialize, Clone, Debug)]
pub struct DesktopWin {
    pub app: String,
    pub icon: Option<String>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Desktop {
    pub id: String,
    pub name: String,
    pub wins: Vec<DesktopWin>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Desktops {
    pub list: Vec<Desktop>,
    pub current: usize,
}

fn guid_text(b: &[u8]) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// Identifiants des bureaux (dans l'ordre) et index du bureau actuel.
fn ids() -> (Vec<String>, usize) {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(k) = hkcu.open_subkey(KEY) else { return (Vec::new(), 0) };
    let raw = k.get_raw_value("VirtualDesktopIDs").map(|v| v.bytes).unwrap_or_default();
    let list: Vec<String> = raw.chunks_exact(16).map(guid_text).collect();
    // Selon la version de Windows, le bureau actuel est rangé ici ou par session.
    let mut cur = k.get_raw_value("CurrentVirtualDesktop").ok().map(|v| v.bytes);
    if cur.is_none() {
        if let Ok(si) = hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo") {
            for s in si.enum_keys().flatten() {
                if let Ok(v) = si.open_subkey(format!(r"{s}\VirtualDesktops")).and_then(|k| k.get_raw_value("CurrentVirtualDesktop")) {
                    cur = Some(v.bytes);
                }
            }
        }
    }
    let cur = cur.filter(|b| b.len() == 16).map(|b| guid_text(&b));
    let idx = cur.and_then(|c| list.iter().position(|i| *i == c)).unwrap_or(0);
    (list, idx)
}

fn name_of(id: &str, i: usize) -> String {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(format!(r"{KEY}\Desktops\{id}"))
        .and_then(|k| k.get_value::<String, _>("Name"))
        .ok()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("Bureau {}", i + 1))
}

/// Les bureaux, avec les fenêtres de chacun sur l'écran donné (rectangle en pixels réels).
pub fn get(app: &AppHandle, screen: (i32, i32, i32, i32)) -> Desktops {
    let (ids, current) = ids();
    let mut list: Vec<Desktop> = ids.iter().enumerate().map(|(i, id)| Desktop { id: id.clone(), name: name_of(id, i), wins: Vec::new() }).collect();
    if list.is_empty() {
        list.push(Desktop { id: String::new(), name: "Bureau 1".into(), wins: Vec::new() });
    }
    #[cfg(windows)]
    for (desk, rect, exe) in win::windows() {
        let (l, t, r, b) = rect;
        let (mx, my, mw, mh) = screen;
        let (cx, cy) = ((l + r) / 2, (t + b) / 2);
        if cx < mx || cx >= mx + mw || cy < my || cy >= my + mh || r - l < 60 || b - t < 40 {
            continue;
        }
        let Some(d) = list.iter_mut().find(|d| d.id.eq_ignore_ascii_case(&desk)) else { continue };
        let name = crate::services::windows::app_name(app, &exe);
        d.wins.push(DesktopWin {
            app: name,
            icon: crate::services::windows::app_icon(app, &exe),
            x: (l - mx) as f64 / mw as f64,
            y: (t - my) as f64 / mh as f64,
            w: (r - l) as f64 / mw as f64,
            h: (b - t) as f64 / mh as f64,
        });
    }
    for d in &mut list {
        d.wins.reverse(); // de l'arrière vers l'avant, pour les dessiner dans l'ordre
        d.wins.truncate(12);
    }
    Desktops { list, current }
}

/// Va au bureau `target` (Win+Ctrl+← ou → autant de fois que nécessaire).
pub fn switch_to(target: usize) {
    let (ids, cur) = ids();
    if target >= ids.len() || target == cur {
        return;
    }
    #[cfg(windows)]
    {
        let right = target > cur;
        for _ in 0..cur.abs_diff(target) {
            win::combo(if right { win::Key::Right } else { win::Key::Left });
            std::thread::sleep(Duration::from_millis(90));
        }
    }
}

/// Nouveau bureau (Win+Ctrl+D), puis retour sur le bureau d'où l'on vient, comme le « + » du Mac.
pub fn add() {
    let (ids, cur) = ids();
    #[cfg(windows)]
    {
        win::combo(win::Key::D);
        std::thread::sleep(Duration::from_millis(250));
        for _ in 0..ids.len().saturating_sub(cur) {
            win::combo(win::Key::Left);
            std::thread::sleep(Duration::from_millis(90));
        }
    }
    #[cfg(not(windows))]
    let _ = (ids, cur);
}

/// Supprime un bureau : ses fenêtres passent sur le bureau voisin (Win+Ctrl+F4), puis retour au bureau
/// où l'on était s'il existe encore.
pub fn remove(target: usize) {
    let (ids, cur) = ids();
    if ids.len() < 2 || target >= ids.len() {
        return;
    }
    switch_to(target);
    std::thread::sleep(Duration::from_millis(200));
    #[cfg(windows)]
    win::combo(win::Key::F4);
    std::thread::sleep(Duration::from_millis(250));
    if target != cur {
        switch_to(if cur > target { cur - 1 } else { cur });
    }
}

#[cfg(windows)]
mod win {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_D, VK_F4,
        VK_LEFT, VK_LWIN, VK_RIGHT,
    };
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE, GW_OWNER,
        WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };

    const DWM_CLOAKED_SHELL: u32 = 0x2;

    /// Fenêtres de tous les bureaux, du premier plan vers l'arrière : (bureau, rectangle, exe).
    pub fn windows() -> Vec<(String, (i32, i32, i32, i32), String)> {
        struct Ctx {
            mgr: IVirtualDesktopManager,
            me: u32,
            out: Vec<(String, (i32, i32, i32, i32), String)>,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp.0 as *mut Ctx);
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
                return true.into();
            }
            if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.0.is_null()) {
                return true.into();
            }
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
                return true.into();
            }
            // Cachée par Windows : seulement si c'est parce qu'elle est sur un autre bureau.
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4).is_ok() && cloaked != 0 && cloaked != DWM_CLOAKED_SHELL {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == ctx.me {
                return true.into();
            }
            let Ok(desk) = ctx.mgr.GetWindowDesktopId(hwnd) else { return true.into() };
            if desk == windows::core::GUID::zeroed() {
                return true.into();
            }
            let mut r = RECT::default();
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
                return true.into();
            }
            let Some(exe) = crate::services::windows::exe_of_window(hwnd.0 as isize, pid) else { return true.into() };
            let file = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
            if file == "textinputhost.exe" || file == "applicationframehost.exe" {
                return true.into();
            }
            ctx.out.push((format!("{{{desk:?}}}"), (r.left, r.top, r.right, r.bottom), exe));
            true.into()
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(mgr) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) else { return Vec::new() };
            let mut ctx = Ctx { mgr, me: std::process::id(), out: Vec::new() };
            let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
            ctx.out
        }
    }

    pub enum Key {
        Left,
        Right,
        D,
        F4,
    }

    fn input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
        if vk == VK_LEFT || vk == VK_RIGHT {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
    }

    /// Win+Ctrl+touche, envoyé d'un bloc.
    pub fn combo(k: Key) {
        let vk = match k {
            Key::Left => VK_LEFT,
            Key::Right => VK_RIGHT,
            Key::D => VK_D,
            Key::F4 => VK_F4,
        };
        let seq = [input(VK_LWIN, false), input(VK_CONTROL, false), input(vk, false), input(vk, true), input(VK_CONTROL, true), input(VK_LWIN, true)];
        unsafe {
            SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        }
    }
}
