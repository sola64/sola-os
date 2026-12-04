//! Aperçu rapide (Quick Look du Mac) : barre Espace sur un fichier sélectionné dans l'Explorateur
//! ou sur le bureau → grand aperçu (image, vidéo, PDF, document : la vignette de Windows ; texte et
//! code : le début du fichier). Espace ou Échap referme. Réglages › Général.
//!
//! Le crochet clavier ne fait presque rien : il regarde seulement si la touche est Espace (sans
//! modificateur) et si le focus est dans la liste des fichiers (pas dans un champ de texte, ni
//! pendant un renommage). Tout le reste (trouver le fichier sélectionné) se fait sur un autre thread.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;

static STARTED: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);
static TX: Mutex<Option<Sender<isize>>> = Mutex::new(None);

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub path: String,
    pub name: String,
    pub folder: bool,
    pub size: u64,
    pub modified: i64,
    pub ext: String,
    /// Vignette (data URL PNG) : image, vidéo, PDF, document…
    pub image: Option<String>,
    /// Début d'un fichier texte.
    pub text: Option<String>,
    /// Nombre d'éléments d'un dossier.
    pub items: Option<usize>,
}

static LAST: Mutex<Option<Preview>> = Mutex::new(None);

pub fn pending() -> Option<Preview> {
    LAST.lock().unwrap().clone()
}

/// Active ou coupe l'Aperçu rapide (réglage).
pub fn sync(on: bool) {
    ON.store(on, Ordering::SeqCst);
    if on && !STARTED.swap(true, Ordering::SeqCst) {
        start();
    }
}

const TEXT_EXT: [&str; 32] = [
    "txt", "md", "json", "log", "csv", "ini", "cfg", "conf", "xml", "html", "htm", "css", "js", "ts", "tsx", "jsx", "rs", "py", "c", "cpp", "h",
    "hpp", "cs", "java", "yml", "yaml", "toml", "bat", "ps1", "sh", "lua", "sql",
];

pub fn build(path: &Path) -> Preview {
    let meta = std::fs::metadata(path).ok();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let folder = meta.as_ref().is_some_and(|m| m.is_dir());
    let mut p = Preview {
        path: path.to_string_lossy().to_string(),
        name: path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string_lossy().to_string()),
        folder,
        size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
        modified: meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0),
        ext: ext.clone(),
        ..Default::default()
    };
    if folder {
        p.items = std::fs::read_dir(path).ok().map(|r| r.count());
    }
    if !folder && TEXT_EXT.contains(&ext.as_str()) && p.size < 4 << 20 {
        if let Ok(bytes) = std::fs::read(path) {
            let head = &bytes[..bytes.len().min(60_000)];
            p.text = Some(String::from_utf8_lossy(head).into_owned());
        }
    }
    if p.text.is_none() {
        use base64::Engine;
        let size = if folder { 256 } else { 1024 };
        p.image = super::favorites::extract_thumbnail(path, size).map(|png| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)));
    }
    p
}

fn show(path: PathBuf) {
    let preview = build(&path);
    *LAST.lock().unwrap() = Some(preview.clone());
    let app = crate::modules::screens::app();
    crate::modules::screens::on_main(app, move |app| crate::modules::quicklook::open(app, preview));
}

#[cfg(windows)]
fn start() {
    let (tx, rx) = channel::<isize>();
    *TX.lock().unwrap() = Some(tx);
    // Thread de travail : trouve le fichier sélectionné dans la fenêtre de l'Explorateur.
    std::thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        while let Ok(hwnd) = rx.recv() {
            if let Some(p) = selected(hwnd) {
                show(p);
            }
        }
    });
    // Thread du crochet clavier (il lui faut sa propre boucle de messages).
    std::thread::spawn(|| unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, SetWindowsHookExW, TranslateMessage, MSG, WH_KEYBOARD_LL};
        if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).is_err() {
            crate::config::log("aperçu rapide : crochet clavier refusé");
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
}

#[cfg(not(windows))]
fn start() {}

#[cfg(windows)]
static SWALLOWED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
fn class_of(h: windows::Win32::Foundation::HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

#[cfg(windows)]
unsafe extern "system" fn hook(code: i32, wparam: windows::Win32::Foundation::WPARAM, lparam: windows::Win32::Foundation::LPARAM) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE};
    use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, GUITHREADINFO, KBDLLHOOKSTRUCT, WM_KEYDOWN, WM_KEYUP};
    if code >= 0 && ON.load(Ordering::Relaxed) {
        let k = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if k.vkCode == VK_SPACE.0 as u32 && k.flags.0 & 0x10 == 0 {
            let msg = wparam.0 as u32;
            if msg == WM_KEYUP && SWALLOWED.swap(false, Ordering::Relaxed) {
                return windows::Win32::Foundation::LRESULT(1);
            }
            if msg == WM_KEYDOWN {
                let down = |vk: u16| GetAsyncKeyState(vk as i32) as u16 & 0x8000 != 0;
                let mods = down(VK_SHIFT.0) || down(VK_CONTROL.0) || down(VK_MENU.0) || down(VK_LWIN.0) || down(VK_RWIN.0);
                let fg = GetForegroundWindow();
                if !mods && !fg.is_invalid() && !crate::services::watchdog::game() {
                    let top = class_of(fg);
                    let explorer = top == "CabinetWClass";
                    let desktop = top == "Progman" || top == "WorkerW";
                    if explorer || desktop {
                        let tid = GetWindowThreadProcessId(fg, None);
                        let mut gi = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
                        if GetGUIThreadInfo(tid, &mut gi).is_ok() && !gi.hwndFocus.is_invalid() {
                            let focus = class_of(gi.hwndFocus);
                            // Liste des fichiers (pas la barre d'adresse, la recherche, ni un renommage en cours).
                            let list = (explorer && focus == "DirectUIHWND") || (desktop && focus == "SysListView32");
                            if list {
                                if let Some(tx) = TX.lock().unwrap().as_ref() {
                                    let _ = tx.send(fg.0 as isize);
                                }
                                SWALLOWED.store(true, Ordering::Relaxed);
                                return windows::Win32::Foundation::LRESULT(1);
                            }
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Premier élément sélectionné dans la fenêtre de l'Explorateur `hwnd` (onglet actif) ou sur le bureau.
#[cfg(windows)]
fn selected(hwnd: isize) -> Option<PathBuf> {
    use windows::core::Interface;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, IServiceProvider, CLSCTX_ALL};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{
        IFolderView, IShellBrowser, IShellItemArray, IShellWindows, ShellWindows, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVGIO_SELECTION,
        SWC_DESKTOP, SWFO_NEEDDISPATCH,
    };
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let mut browsers: Vec<IShellBrowser> = Vec::new();
        let top = HWND(hwnd as _);
        let desk = class_of(top);
        if desk == "Progman" || desk == "WorkerW" {
            let mut h = 0i32;
            let empty = VARIANT::default();
            if let Ok(d) = windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH) {
                if let Ok(sp) = d.cast::<IServiceProvider>() {
                    if let Ok(b) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) {
                        browsers.push(b);
                    }
                }
            }
        } else {
            for i in 0..windows.Count().unwrap_or(0) {
                let Ok(d) = windows.Item(&VARIANT::from(i)) else { continue };
                let Ok(sp) = d.cast::<IServiceProvider>() else { continue };
                let Ok(b) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
                if b.GetWindow().ok() == Some(top) {
                    browsers.push(b);
                }
            }
        }
        for b in browsers {
            let Ok(view) = b.QueryActiveShellView() else { continue };
            // Plusieurs onglets dans la même fenêtre : celui qui est affiché.
            if let Ok(vh) = view.GetWindow() {
                if !IsWindowVisible(vh).as_bool() {
                    continue;
                }
            }
            let Ok(fv) = view.cast::<IFolderView>() else { continue };
            let Ok(items) = fv.Items::<IShellItemArray>(SVGIO_SELECTION) else { continue };
            if items.GetCount().unwrap_or(0) == 0 {
                continue;
            }
            let item = items.GetItemAt(0).ok()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = name.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
            if !s.is_empty() {
                return Some(PathBuf::from(s));
            }
        }
        None
    }
}
