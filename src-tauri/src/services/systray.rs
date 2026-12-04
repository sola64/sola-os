//! Icônes de la zone de notification (celles de la flèche « Afficher les icônes cachées » de Windows),
//! avec leurs vrais clics : clic gauche comme sur la barre des tâches, clic droit = le menu de l'appli.
//!
//! Windows ne donne pas ces icônes aux autres applis. Mais chaque appli qui pose une icône l'envoie à
//! la première fenêtre « Shell_TrayWnd » qu'elle trouve. Sola OS crée donc une fenêtre de ce nom tout
//! en haut de la pile : il lit l'icône au passage puis la transmet telle quelle à la vraie barre des
//! tâches (rien ne change pour Windows). C'est ce que font les autres barres de menus pour Windows.
//! Au démarrage, le message « TaskbarCreated » (celui d'un redémarrage de l'Explorateur) demande aux
//! applis de renvoyer leurs icônes. Si Sola OS se ferme, les applis reparlent directement à Windows.

use serde::Serialize;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TrayIcon {
    pub id: String,
    pub name: String,
    pub tip: String,
    pub exe: String,
    pub icon: Option<String>,
}

#[cfg(windows)]
pub use win::{click, list, real_tray, sync};

#[cfg(not(windows))]
pub fn list() -> Vec<TrayIcon> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn click(_: &str, _: &str) {}
#[cfg(not(windows))]
pub fn sync(_: &tauri::AppHandle) {}

#[cfg(windows)]
mod win {
    use super::TrayIcon;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tauri::Emitter;
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetObjectW, SelectObject, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub const EVENT: &str = "sola://systray";

    const NIM_ADD: u32 = 0;
    const NIM_MODIFY: u32 = 1;
    const NIM_DELETE: u32 = 2;
    const NIM_SETVERSION: u32 = 4;
    const NIF_MESSAGE: u32 = 0x01;
    const NIF_ICON: u32 = 0x02;
    const NIF_TIP: u32 = 0x04;
    const NIF_STATE: u32 = 0x08;
    const NIF_GUID: u32 = 0x20;
    const NIS_HIDDEN: u32 = 0x01;
    const NIN_SELECT: u32 = WM_USER;
    /// Signature des messages d'icônes que Windows envoie à la barre des tâches.
    const TRAY_MAGIC: u32 = 0x3475_3423;

    struct Entry {
        hwnd: isize,
        uid: u32,
        guid: Option<[u8; 16]>,
        callback: u32,
        version: u32,
        hidden: bool,
        tip: String,
        icon: Option<String>,
        pid: u32,
        exe: String,
    }

    impl Entry {
        fn id(&self) -> String {
            match self.guid {
                Some(g) => g.iter().map(|b| format!("{b:02x}")).collect(),
                None => format!("{:x}-{}", self.hwnd, self.uid),
            }
        }
    }

    static HOOK: AtomicIsize = AtomicIsize::new(0);
    static STARTING: AtomicBool = AtomicBool::new(false);
    static DIRTY: AtomicBool = AtomicBool::new(false);
    static ENTRIES: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
    /// Pendant les quelques secondes qui suivent « TaskbarCreated », les applis renvoient des icônes que
    /// la barre des tâches a déjà : on ne leur répond pas « échec ».
    static RESYNC_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn wanted(app: &tauri::AppHandle) -> bool {
        crate::config::get(app)
            .modules
            .get("menubar")
            .is_some_and(|m| m.enabled && m.options["showTrayApps"].as_bool() != Some(false))
    }

    /// Démarre ou arrête l'écoute selon les réglages de la barre des menus.
    pub fn sync(app: &tauri::AppHandle) {
        let hook = HOOK.load(Ordering::SeqCst);
        if wanted(app) {
            if hook == 0 && !STARTING.swap(true, Ordering::SeqCst) {
                std::thread::Builder::new().name("sola-systray".into()).spawn(run).ok();
            }
        } else if hook != 0 {
            unsafe { PostMessageW(hook as HWND, WM_CLOSE, 0, 0) };
        }
    }

    /// La vraie barre des tâches de Windows (pas la fenêtre de Sola OS du même nom).
    pub fn real_tray() -> Option<isize> {
        let class = wide("Shell_TrayWnd");
        let hook = HOOK.load(Ordering::SeqCst);
        let mut after: HWND = std::ptr::null_mut();
        unsafe {
            loop {
                let h = FindWindowExW(std::ptr::null_mut(), after, class.as_ptr(), std::ptr::null());
                if h.is_null() {
                    return None;
                }
                if h as isize != hook {
                    return Some(h as isize);
                }
                after = h;
            }
        }
    }

    fn run() {
        unsafe {
            let class = wide("Shell_TrayWnd");
            let hinst = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: hinst,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                crate::config::log("icônes cachées : fenêtre impossible");
                STARTING.store(false, Ordering::SeqCst);
                return;
            }
            HOOK.store(hwnd as isize, Ordering::SeqCst);
            STARTING.store(false, Ordering::SeqCst);
            stay_first(hwnd);
            SetTimer(hwnd, 1, 1000, None);
            *RESYNC_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(15));
            let created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            PostMessageW(HWND_BROADCAST, created, 0, 0);
            crate::config::log("icônes cachées : écoute des icônes de la zone de notification");

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            HOOK.store(0, Ordering::SeqCst);
            UnregisterClassW(class.as_ptr(), hinst);
            ENTRIES.lock().unwrap().clear();
            emit();
            crate::config::log("icônes cachées : écoute arrêtée");
        }
    }

    /// Notre fenêtre doit rester la première « Shell_TrayWnd » trouvée (l'Explorateur remonte la sienne).
    /// Elle prend aussi la place de la vraie barre des tâches (invisible) : les applis qui demandent
    /// où est la barre pour placer leurs fenêtres obtiennent la bonne réponse.
    unsafe fn stay_first(hwnd: HWND) {
        let class = wide("Shell_TrayWnd");
        let first = FindWindowW(class.as_ptr(), std::ptr::null()) == hwnd;
        let mut want = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if let Some(real) = real_tray() {
            GetWindowRect(real as HWND, &mut want);
        }
        let mut have = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(hwnd, &mut have);
        let same = (have.left, have.top, have.right, have.bottom) == (want.left, want.top, want.right, want.bottom);
        if !first || !same {
            let flags = SWP_NOACTIVATE | if first { SWP_NOZORDER } else { 0 };
            SetWindowPos(hwnd, HWND_TOPMOST, want.left, want.top, want.right - want.left, want.bottom - want.top, flags);
        }
    }

    #[repr(C)]
    struct CopyData {
        dw_data: usize,
        cb_data: u32,
        lp_data: *const u8,
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_COPYDATA => {
                let cds = &*(lp as *const CopyData);
                let mut add = false;
                if cds.dw_data == 1 && !cds.lp_data.is_null() {
                    let data = std::slice::from_raw_parts(cds.lp_data, cds.cb_data as usize);
                    add = on_icon_message(data) == Some(NIM_ADD);
                }
                let r = forward(msg, wp, lp, true);
                if cds.dw_data == 1 {
                    let resync = RESYNC_UNTIL.lock().unwrap().is_some_and(|t| Instant::now() < t);
                    match r {
                        Some(0) if add && resync => 1,
                        Some(v) => v,
                        None => 1,
                    }
                } else {
                    r.unwrap_or(0)
                }
            }
            WM_TIMER => {
                stay_first(hwnd);
                prune();
                if DIRTY.swap(false, Ordering::SeqCst) {
                    emit();
                }
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            // Commandes privées destinées à la barre des tâches : on les lui transmet.
            WM_COMMAND | WM_USER..=0x7FFF => forward(msg, wp, lp, InSendMessage() != 0).unwrap_or(0),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    unsafe fn forward(msg: u32, wp: WPARAM, lp: LPARAM, sent: bool) -> Option<LRESULT> {
        let real = real_tray()? as HWND;
        if !sent {
            PostMessageW(real, msg, wp, lp);
            return Some(0);
        }
        let mut res: usize = 0;
        let ok = SendMessageTimeoutW(real, msg, wp, lp, SMTO_ABORTIFHUNG, 3000, &mut res);
        (ok != 0).then_some(res as LRESULT)
    }

    fn rd32(d: &[u8], off: usize) -> Option<u32> {
        d.get(off..off + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn rd_str(d: &[u8], off: usize, chars: usize) -> Option<String> {
        let b = d.get(off..off + chars * 2)?;
        let w: Vec<u16> = b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
        Some(String::from_utf16_lossy(&w))
    }

    /// Lit un message d'icône (même format que celui reçu par la barre des tâches) ; renvoie l'action.
    unsafe fn on_icon_message(d: &[u8]) -> Option<u32> {
        if rd32(d, 0)? != TRAY_MAGIC {
            return None;
        }
        let action = rd32(d, 4)?;
        // NOTIFYICONDATA à partir de l'octet 8, poignées en 32 bits.
        let size = rd32(d, 8)? as usize;
        let nid = d.get(8..8 + size.min(d.len() - 8))?;
        let n = |off: usize| rd32(nid, off);
        let hwnd = n(4)? as i32 as isize;
        let uid = n(8)?;
        let flags = n(12)?;
        let v1 = size <= 88; // ancienne version : info-bulle de 64 caractères
        let guid = if flags & NIF_GUID != 0 { nid.get(936..952).map(|g| <[u8; 16]>::try_from(g).unwrap()) } else { None };

        let mut list = ENTRIES.lock().unwrap();
        let mut changed = true;
        let pos = list.iter().position(|e| match (guid, e.guid) {
            (Some(g), Some(h)) => g == h,
            _ => e.hwnd == hwnd && e.uid == uid,
        });
        match action {
            NIM_DELETE => {
                if let Some(i) = pos {
                    list.remove(i);
                }
            }
            NIM_SETVERSION => {
                if let (Some(i), Some(v)) = (pos, n(800)) {
                    list[i].version = v;
                }
            }
            NIM_ADD | NIM_MODIFY => {
                let i = match pos {
                    Some(i) => i,
                    None if action == NIM_ADD => {
                        let (pid, exe) = owner(hwnd);
                        list.push(Entry { hwnd, uid, guid, callback: 0, version: 0, hidden: false, tip: String::new(), icon: None, pid, exe });
                        list.len() - 1
                    }
                    None => return Some(action),
                };
                let e = &mut list[i];
                let before = (e.hwnd, e.callback, e.hidden, e.tip.clone(), e.icon.clone());
                e.hwnd = hwnd;
                e.uid = uid;
                if flags & NIF_MESSAGE != 0 {
                    e.callback = n(16).unwrap_or(0);
                }
                if flags & NIF_ICON != 0 {
                    let h = n(20).unwrap_or(0) as i32 as isize;
                    let png = if h != 0 { icon_png(h as HICON) } else { None };
                    if png.is_some() || h == 0 {
                        e.icon = png;
                    }
                }
                if flags & NIF_TIP != 0 {
                    e.tip = rd_str(nid, 24, if v1 { 64 } else { 128 }).unwrap_or_default();
                }
                if flags & NIF_STATE != 0 && !v1 {
                    if let (Some(st), Some(mask)) = (n(280), n(284)) {
                        if mask & NIS_HIDDEN != 0 {
                            e.hidden = st & NIS_HIDDEN != 0;
                        }
                    }
                }
                // Beaucoup d'applis renvoient la même icône en boucle : on ne prévient que si elle a changé.
                changed = before != (e.hwnd, e.callback, e.hidden, e.tip.clone(), e.icon.clone());
            }
            _ => return Some(action),
        }
        if changed {
            DIRTY.store(true, Ordering::SeqCst);
        }
        Some(action)
    }

    unsafe fn owner(hwnd: isize) -> (u32, String) {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd as HWND, &mut pid);
        let mut exe = String::new();
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !h.is_null() {
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 {
                exe = String::from_utf16_lossy(&buf[..len as usize]);
            }
            CloseHandle(h);
        }
        (pid, exe)
    }

    /// Icône (poignée Windows) → PNG en data URL. Dessinée sur noir puis sur blanc pour retrouver la
    /// transparence, quel que soit le format de l'icône.
    unsafe fn icon_png(h: HICON) -> Option<String> {
        let mut ii: ICONINFO = std::mem::zeroed();
        if GetIconInfo(h, &mut ii) == 0 {
            return None;
        }
        let mut bm: BITMAP = std::mem::zeroed();
        let src = if !ii.hbmColor.is_null() { ii.hbmColor } else { ii.hbmMask };
        GetObjectW(src, std::mem::size_of::<BITMAP>() as i32, &mut bm as *mut _ as *mut _);
        let mut size = bm.bmWidth;
        if !ii.hbmColor.is_null() {
            DeleteObject(ii.hbmColor);
        }
        if !ii.hbmMask.is_null() {
            DeleteObject(ii.hbmMask);
        }
        if !(8..=256).contains(&size) {
            size = 32;
        }
        let size = size.min(64);
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, dib);
        let n = (size * size * 4) as usize;
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, n);
        let mut draw = |bg: u8| -> Vec<u8> {
            px.fill(bg);
            DrawIconEx(dc, 0, 0, h, size, size, 0, std::ptr::null_mut(), DI_NORMAL);
            GdiFlush();
            px.to_vec()
        };
        let black = draw(0);
        let white = draw(255);
        SelectObject(dc, old);
        DeleteObject(dib);
        DeleteDC(dc);

        let mut rgba = vec![0u8; n];
        for i in (0..n).step_by(4) {
            let a = 255 - (white[i + 1] as i32 - black[i + 1] as i32).clamp(0, 255);
            let un = |c: u8| if a == 0 { 0 } else { ((c as i32 * 255 + a / 2) / a).min(255) as u8 };
            rgba[i] = un(black[i + 2]);
            rgba[i + 1] = un(black[i + 1]);
            rgba[i + 2] = un(black[i]);
            rgba[i + 3] = a as u8;
        }
        if rgba.chunks(4).all(|p| p[3] == 0) {
            return None;
        }
        use base64::Engine;
        let png = crate::services::clipboard::encode_png(size as u32, size as u32, &rgba)?;
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
    }

    /// Retire les icônes des applis fermées sans prévenir (plantage…).
    fn prune() {
        let mut list = ENTRIES.lock().unwrap();
        let before = list.len();
        list.retain(|e| unsafe { IsWindow(e.hwnd as HWND) } != 0);
        if list.len() != before {
            DIRTY.store(true, Ordering::SeqCst);
        }
    }

    fn emit() {
        std::thread::spawn(|| {
            let _ = crate::modules::screens::app().emit(EVENT, list());
        });
    }

    /// Les icônes visibles des autres applis, dans l'ordre où elles sont apparues.
    pub fn list() -> Vec<TrayIcon> {
        let app = crate::modules::screens::app();
        let me = std::process::id();
        let raw: Vec<(String, String, String, Option<String>)> = ENTRIES
            .lock()
            .unwrap()
            .iter()
            .filter(|e| !e.hidden && e.pid != me && e.callback != 0)
            .map(|e| (e.id(), e.tip.clone(), e.exe.clone(), e.icon.clone()))
            .collect();
        raw.into_iter()
            .map(|(id, tip, exe, icon)| {
                let first = tip.lines().next().unwrap_or("").trim().to_string();
                let name = if !first.is_empty() { first } else if !exe.is_empty() { crate::services::windows::app_name(app, &exe) } else { "Appli".into() };
                TrayIcon { id, name, tip, exe, icon }
            })
            .collect()
    }

    /// Clic sur une icône, comme sur la barre des tâches : « left », « double » ou « right » (son menu).
    pub fn click(id: &str, button: &str) {
        let (hwnd, uid, cb, ver, pid) = {
            let list = ENTRIES.lock().unwrap();
            let Some(e) = list.iter().find(|e| e.id() == id) else { return };
            (e.hwnd as HWND, e.uid, e.callback, e.version, e.pid)
        };
        if cb == 0 {
            return;
        }
        unsafe {
            // L'appli doit pouvoir passer devant (son menu, sa fenêtre).
            AllowSetForegroundWindow(pid);
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            let send = |m: u32| {
                let (w, l) = if ver >= 4 {
                    (((pt.y as u32 & 0xFFFF) << 16 | (pt.x as u32 & 0xFFFF)) as usize, ((uid & 0xFFFF) << 16 | (m & 0xFFFF)) as isize)
                } else {
                    (uid as usize, m as isize)
                };
                PostMessageW(hwnd, cb, w, l);
            };
            match button {
                "right" => {
                    send(WM_RBUTTONDOWN);
                    send(WM_RBUTTONUP);
                    if ver >= 3 {
                        send(WM_CONTEXTMENU);
                    }
                }
                "double" => {
                    send(WM_LBUTTONDOWN);
                    send(WM_LBUTTONUP);
                    send(WM_LBUTTONDBLCLK);
                    send(WM_LBUTTONUP);
                }
                _ => {
                    send(WM_LBUTTONDOWN);
                    send(WM_LBUTTONUP);
                    if ver >= 3 {
                        send(NIN_SELECT);
                    }
                }
            }
        }
    }
}
