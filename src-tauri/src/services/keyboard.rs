//! Barre des menus : boutons Rechercher / Vue des tâches (s'ils sont affichés sur la barre des tâches
//! de Windows) et langue du clavier de l'appli au premier plan (FR, EN…), un clic pour changer.

use serde::Serialize;

#[derive(Serialize, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Keyboard {
    /// Code court (« FR », « EN »…) de la disposition de l'appli au premier plan.
    pub code: String,
    /// Nom complet (« Français (France) »…), pour l'infobulle.
    pub name: String,
    /// Plusieurs dispositions installées (sinon rien à afficher).
    pub several: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TaskbarButtons {
    pub search: bool,
    pub taskview: bool,
}

/// Les boutons que l'utilisateur a laissés sur la barre des tâches de Windows.
pub fn taskbar_buttons() -> TaskbarButtons {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        let cu = winreg::RegKey::predef(HKEY_CURRENT_USER);
        let search = cu
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Search")
            .and_then(|k| k.get_value::<u32, _>("SearchboxTaskbarMode"))
            .map(|v| v != 0)
            .unwrap_or(true);
        let taskview = cu
            .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced")
            .and_then(|k| k.get_value::<u32, _>("ShowTaskViewButton"))
            .map(|v| v != 0)
            .unwrap_or(true);
        return TaskbarButtons { search, taskview };
    }
    #[cfg(not(windows))]
    TaskbarButtons::default()
}

#[cfg(windows)]
fn code_of(lang: u16) -> (&'static str, &'static str) {
    match lang & 0x3ff {
        0x0c => ("FR", "Français"),
        0x09 => ("EN", "Anglais"),
        0x07 => ("DE", "Allemand"),
        0x0a => ("ES", "Espagnol"),
        0x10 => ("IT", "Italien"),
        0x13 => ("NL", "Néerlandais"),
        0x16 => ("PT", "Portugais"),
        0x19 => ("RU", "Russe"),
        0x04 => ("ZH", "Chinois"),
        0x11 => ("JA", "Japonais"),
        0x12 => ("KO", "Coréen"),
        0x01 => ("AR", "Arabe"),
        0x15 => ("PL", "Polonais"),
        0x1f => ("TR", "Turc"),
        0x0d => ("HE", "Hébreu"),
        0x22 => ("UK", "Ukrainien"),
        0x2a => ("VI", "Vietnamien"),
        _ => ("??", "Autre langue"),
    }
}

pub fn current() -> Keyboard {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList};
        use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
        let fg = target();
        let tid = GetWindowThreadProcessId(fg, None);
        let hkl = GetKeyboardLayout(tid);
        let lang = (hkl.0 as usize & 0xffff) as u16;
        let (code, name) = code_of(lang);
        let n = GetKeyboardLayoutList(None);
        return Keyboard { code: code.into(), name: name.into(), several: n > 1 };
    }
    #[cfg(not(windows))]
    Keyboard::default()
}

/// Passe à la disposition suivante pour l'appli au premier plan (comme Alt+Maj).
pub fn next() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, PostMessageW, WM_INPUTLANGCHANGEREQUEST};
        let fg = target();
        let cur = GetKeyboardLayout(GetWindowThreadProcessId(fg, None));
        let n = GetKeyboardLayoutList(None).max(0) as usize;
        if n < 2 {
            return;
        }
        let mut list = vec![HKL::default(); n];
        GetKeyboardLayoutList(Some(&mut list));
        let i = list.iter().position(|h| h.0 == cur.0).unwrap_or(0);
        let nxt = list[(i + 1) % n];
        let _ = PostMessageW(Some(fg), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(nxt.0 as isize));
    }
}

/// L'appli au premier plan telle que la barre des menus la suit (un clic sur la barre ne la change pas).
#[cfg(windows)]
fn target() -> windows::Win32::Foundation::HWND {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let app = crate::modules::screens::app();
    let a = crate::modules::menubar::active(app);
    match a.hwnd.parse::<isize>() {
        Ok(h) if h != 0 => windows::Win32::Foundation::HWND(h as _),
        _ => unsafe { GetForegroundWindow() },
    }
}
