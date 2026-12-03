//! Menus de l'appli au premier plan (Fichier, Édition, Affichage…) pour la barre des menus.
//!
//! Deux sources, comme le permet Windows :
//! - **Menus classiques** (Win32 : Notepad++, VLC, 7-Zip, vieux logiciels…) : on lit la barre de menus
//!   de la fenêtre et ses sous-menus ; un clic dans Sola envoie la commande à l'appli (WM_COMMAND),
//!   exactement comme si on avait cliqué dans son propre menu.
//! - **Menus modernes** (exposés par l'accessibilité de Windows, UI Automation) : on lit seulement les
//!   titres ; un clic remet l'appli au premier plan et ouvre SON menu.
//!
//! Beaucoup d'applis récentes (Chrome, Discord, applis du Store…) n'ont pas de menu du tout :
//! la barre garde alors seulement le menu de l'appli.

use serde::Serialize;

#[derive(Serialize, Clone, Default)]
pub struct MenuEntry {
    pub label: String,
    /// Raccourci affiché (« Ctrl+S »).
    pub kbd: String,
    /// Identifiant de commande (menus classiques) ; 0 = titre de sous-menu ou séparateur.
    pub id: u32,
    pub sep: bool,
    pub disabled: bool,
    pub checked: bool,
    /// Sous-menu imbriqué (un niveau, affiché à plat avec un titre).
    pub children: Vec<MenuEntry>,
}

#[derive(Serialize, Clone, Default)]
pub struct AppMenus {
    /// "win32", "uia" ou "" (aucun menu).
    pub kind: String,
    pub titles: Vec<String>,
}

fn clean(label: &str) -> (String, String) {
    let (text, kbd) = label.split_once('\t').unwrap_or((label, ""));
    // « &Fichier » → « Fichier » (« && » = un vrai &)
    let text = text.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
    (text.trim().replace("...", "…"), kbd.trim().to_string())
}

#[cfg(windows)]
mod win {
    use super::{clean, AppMenus, MenuEntry};
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetMenu, GetMenuItemCount, GetMenuItemInfoW, IsWindow, PostMessageW, SendMessageTimeoutW, SetForegroundWindow, HMENU,
        MENUITEMINFOW, MFS_CHECKED, MFS_DISABLED, MFT_SEPARATOR, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU,
        SMTO_ABORTIFHUNG, WM_COMMAND, WM_INITMENUPOPUP,
    };

    fn hwnd(s: &str) -> Option<HWND> {
        let v = s.parse::<isize>().ok().filter(|v| *v != 0)?;
        let h = HWND(v as _);
        unsafe { IsWindow(Some(h)).as_bool().then_some(h) }
    }

    unsafe fn item(menu: HMENU, i: u32) -> Option<(MenuEntry, Option<HMENU>)> {
        let mut info = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_STRING | MIIM_SUBMENU | MIIM_ID | MIIM_STATE | MIIM_FTYPE,
            ..Default::default()
        };
        GetMenuItemInfoW(menu, i, true, &mut info).ok()?;
        if info.fType.0 & MFT_SEPARATOR.0 != 0 {
            return Some((MenuEntry { sep: true, ..Default::default() }, None));
        }
        let mut buf = vec![0u16; info.cch as usize + 1];
        info.dwTypeData = PWSTR(buf.as_mut_ptr());
        info.cch += 1;
        GetMenuItemInfoW(menu, i, true, &mut info).ok()?;
        let raw = String::from_utf16_lossy(&buf[..info.cch as usize]);
        let (label, kbd) = clean(&raw);
        if label.is_empty() {
            return None;
        }
        let sub = (!info.hSubMenu.is_invalid()).then_some(info.hSubMenu);
        Some((
            MenuEntry {
                label,
                kbd,
                id: if sub.is_some() { 0 } else { info.wID },
                sep: false,
                disabled: info.fState.0 & MFS_DISABLED.0 != 0,
                checked: info.fState.0 & MFS_CHECKED.0 != 0,
                children: Vec::new(),
            },
            sub,
        ))
    }

    /// Prévient l'appli qu'un sous-menu va s'ouvrir (beaucoup le remplissent à ce moment-là).
    unsafe fn init_popup(h: HWND, menu: HMENU, index: u32) {
        let mut res = 0usize;
        let _ = SendMessageTimeoutW(h, WM_INITMENUPOPUP, WPARAM(menu.0 as usize), LPARAM(index as isize), SMTO_ABORTIFHUNG, 300, Some(&mut res));
    }

    unsafe fn entries(h: HWND, menu: HMENU, depth: u32) -> Vec<MenuEntry> {
        let n = GetMenuItemCount(Some(menu)).max(0) as u32;
        let mut out = Vec::new();
        for i in 0..n.min(60) {
            let Some((mut e, sub)) = item(menu, i) else { continue };
            if let (Some(sub), true) = (sub, depth < 1) {
                init_popup(h, sub, i);
                e.children = entries(h, sub, depth + 1);
            }
            out.push(e);
        }
        // pas de séparateurs en tête, en fin ou doublés
        let mut clean: Vec<MenuEntry> = Vec::new();
        for e in out {
            if e.sep && clean.last().is_none_or(|l| l.sep) {
                continue;
            }
            clean.push(e);
        }
        while clean.last().is_some_and(|l| l.sep) {
            clean.pop();
        }
        clean
    }

    pub fn list(h: &str) -> AppMenus {
        let Some(h) = hwnd(h) else { return AppMenus::default() };
        unsafe {
            let menu = GetMenu(h);
            if !menu.is_invalid() {
                let n = GetMenuItemCount(Some(menu)).max(0) as u32;
                let titles: Vec<String> = (0..n.min(14)).filter_map(|i| item(menu, i)).filter(|(e, _)| !e.sep).map(|(e, _)| e.label).collect();
                if !titles.is_empty() {
                    return AppMenus { kind: "win32".into(), titles };
                }
            }
        }
        if !uia_allowed(h) {
            return AppMenus::default();
        }
        // Une seule lecture par fenêtre : revenir sur une appli ne la réinterroge pas.
        let key = h.0 as isize;
        if let Some(m) = UIA_CACHE.lock().unwrap().get(&key) {
            return m.clone();
        }
        let m = match uia::titles(h) {
            Some(t) if !t.is_empty() => AppMenus { kind: "uia".into(), titles: t },
            _ => AppMenus::default(),
        };
        let mut c = UIA_CACHE.lock().unwrap();
        if c.len() > 200 {
            c.clear();
        }
        c.insert(key, m.clone());
        m
    }

    static UIA_CACHE: std::sync::Mutex<std::collections::BTreeMap<isize, AppMenus>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

    /// Lecture par l'accessibilité de Windows : jamais pour Chrome, Brave, Edge, Discord, VS Code…
    /// (Chromium active alors son mode accessibilité, qui les ralentit durablement), ni Firefox, ni
    /// un jeu ou une vidéo en plein écran. Ces applis n'ont de toute façon pas de barre de menus.
    fn uia_allowed(h: HWND) -> bool {
        let mut buf = [0u16; 128];
        let n = unsafe { GetClassNameW(h, &mut buf) }.max(0) as usize;
        let class = String::from_utf16_lossy(&buf[..n]);
        if class.starts_with("Chrome_WidgetWin") || class.starts_with("MozillaWindowClass") || class == "CEF-OSC-WIDGET" {
            return false;
        }
        !crate::modules::hotcorners::fullscreen_app()
    }

    pub fn submenu(h: &str, index: u32) -> Vec<MenuEntry> {
        let Some(h) = hwnd(h) else { return Vec::new() };
        unsafe {
            let menu = GetMenu(h);
            if menu.is_invalid() {
                return Vec::new();
            }
            // index parmi les titres visibles → index réel (en sautant les séparateurs)
            let n = GetMenuItemCount(Some(menu)).max(0) as u32;
            let real: Vec<(u32, Option<HMENU>)> =
                (0..n).filter_map(|i| item(menu, i).map(|(e, s)| (i, e, s))).filter(|(_, e, _)| !e.sep).map(|(i, _, s)| (i, s)).collect();
            let Some(&(i, Some(sub))) = real.get(index as usize) else { return Vec::new() };
            init_popup(h, sub, i);
            entries(h, sub, 0)
        }
    }

    pub fn run(h: &str, id: u32) {
        let Some(h) = hwnd(h) else { return };
        unsafe {
            let _ = SetForegroundWindow(h);
            let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(id as usize & 0xFFFF), LPARAM(0));
        }
    }

    pub fn open_uia(h: &str, title: &str) {
        let Some(h) = hwnd(h) else { return };
        unsafe {
            let _ = SetForegroundWindow(h);
        }
        uia::expand(h, title);
    }

    mod uia {
        use windows::core::{Interface, BSTR};
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
        use windows::Win32::System::Variant::VARIANT;
        use windows::Win32::UI::Accessibility::{
            CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
            TreeScope_Children, UIA_ControlTypePropertyId, UIA_ExpandCollapsePatternId, UIA_InvokePatternId,
            UIA_MenuBarControlTypeId, UIA_MenuItemControlTypeId,
        };

        unsafe fn automation() -> Option<IUIAutomation> {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()
        }

        unsafe fn items(h: HWND) -> Option<(IUIAutomation, Vec<IUIAutomationElement>)> {
            let ua = automation()?;
            let root = ua.ElementFromHandle(h).ok()?;
            let bar_cond = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_MenuBarControlTypeId.0)).ok()?;
            // Enfants directs, puis petits-enfants seulement : jamais tout l'arbre (très lent sur
            // Chrome, Discord…, et inutile : la barre de menus est toujours tout en haut).
            let bar = root.FindFirst(TreeScope_Children, &bar_cond).ok().or_else(|| {
                let kids = root.FindAll(TreeScope_Children, &ua.CreateTrueCondition().ok()?).ok()?;
                let n = kids.Length().unwrap_or(0).min(20);
                (0..n).filter_map(|i| kids.GetElement(i).ok()).find_map(|k| k.FindFirst(TreeScope_Children, &bar_cond).ok())
            })?;
            let item_cond = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_MenuItemControlTypeId.0)).ok()?;
            let arr = bar.FindAll(TreeScope_Children, &item_cond).ok()?;
            let n = arr.Length().unwrap_or(0);
            let v = (0..n.min(14)).filter_map(|i| arr.GetElement(i).ok()).collect();
            Some((ua, v))
        }

        pub fn titles(h: HWND) -> Option<Vec<String>> {
            unsafe {
                let (_, v) = items(h)?;
                Some(
                    v.iter()
                        .filter_map(|e| e.CurrentName().ok().map(|b: BSTR| b.to_string().replace('&', "").trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect(),
                )
            }
        }

        pub fn expand(h: HWND, title: &str) {
            unsafe {
                let Some((_, v)) = items(h) else { return };
                let Some(el) = v.into_iter().find(|e| e.CurrentName().is_ok_and(|b| b.to_string().replace('&', "").trim() == title)) else { return };
                if let Ok(p) = el.GetCurrentPattern(UIA_ExpandCollapsePatternId) {
                    if let Ok(p) = p.cast::<IUIAutomationExpandCollapsePattern>() {
                        let _ = p.Expand();
                        return;
                    }
                }
                if let Ok(p) = el.GetCurrentPattern(UIA_InvokePatternId) {
                    if let Ok(p) = p.cast::<IUIAutomationInvokePattern>() {
                        let _ = p.Invoke();
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
pub use win::{list, open_uia, run, submenu};

#[cfg(not(windows))]
pub fn list(_: &str) -> AppMenus {
    AppMenus::default()
}
#[cfg(not(windows))]
pub fn submenu(_: &str, _: u32) -> Vec<MenuEntry> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn run(_: &str, _: u32) {}
#[cfg(not(windows))]
pub fn open_uia(_: &str, _: &str) {}
