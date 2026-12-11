//! Commandes appelées depuis le front (`invoke`).
//! Toutes `async` : elles tournent hors du thread UI (création de fenêtres sans blocage).

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tauri_plugin_autostart::ManagerExt;

use crate::modules::{self, island, notch};
use crate::{config, settings, themes};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub version: String,
    pub theme: String,
    pub themes: Vec<Value>,
    pub modules: Vec<modules::ModuleInfo>,
    pub autostart: bool,
    pub themes_dir: String,
}

#[tauri::command]
pub async fn get_snapshot() -> AppSnapshot {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    AppSnapshot {
        version: app.package_info().version.to_string(),
        theme: config::get(app).theme,
        themes: themes::list(app),
        modules: modules::infos(app),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        themes_dir: themes::themes_dir(app).to_string_lossy().to_string(),
    }
}

#[tauri::command]
pub async fn get_theme() -> Value {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    themes::active(app)
}

pub fn apply_theme(app: &AppHandle, id: &str) {
    config::update(app, |c| c.theme = id.to_string());
    themes::broadcast(app);
    modules::notify_config(app);
}

#[tauri::command]
pub async fn set_theme(id: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    apply_theme(app, &id);
}

#[tauri::command]
pub async fn set_module_enabled(id: String, enabled: bool) -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    modules::set_enabled(app, &id, enabled)
}

#[tauri::command]
pub async fn get_module_options(id: String) -> Value {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    config::get(app).modules.get(&id).map(|m| m.options.clone()).unwrap_or_default()
}

#[tauri::command]
pub async fn set_module_options(id: String, options: Value) -> Result<Value, String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    modules::set_options(app, &id, options)
}

#[tauri::command]
pub async fn set_autostart(enabled: bool) -> Result<bool, String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let al = app.autolaunch();
    if enabled { al.enable() } else { al.disable() }.map_err(|e| e.to_string())?;
    Ok(al.is_enabled().unwrap_or(false))
}

#[tauri::command]
pub async fn open_themes_folder() -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let dir = themes::themes_dir(app);
    std::process::Command::new("explorer")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn reload_themes() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    themes::broadcast(app);
    modules::notify_config(app);
}

#[tauri::command]
pub async fn open_settings() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    settings::open_async(app);
}

#[tauri::command]
pub async fn quit_app() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.exit(0);
}

#[tauri::command]
pub fn island_set_hit_rect(app: AppHandle, label: String, rect: island::HitRect) {
    island::set_hit_rect(&app, &label, rect);
}

#[tauri::command]
pub async fn notch_status() -> notch::NotchStatus {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    notch::status(app)
}

#[tauri::command]
pub async fn notch_open_settings() -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    notch::open_settings(app)
}

/// Démarrage automatique propre à NotchIsland (clé Run).
/// Appelé uniquement quand l'utilisateur clique le bouton dans les réglages.
#[tauri::command]
pub async fn notch_set_own_autostart(enabled: bool) -> Result<bool, String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let r = notch::set_own_autostart(app, enabled);
    modules::notify_config(app);
    r
}

/// Pousse une activité dans l'Island (utilisé par les boutons de test des réglages,
/// et plus tard par les services : musique, volume, minuteurs…).
#[tauri::command]
pub fn island_push_activity(app: AppHandle, activity: island::Activity) {
    island::push_activity(&app, activity);
}

#[tauri::command]
pub fn island_end_activity(app: AppHandle, id: String) {
    island::end_activity(&app, &id);
}

// ---------- musique ----------

use crate::services::{audio, calendar, clipboard, devices, favorites, lyrics, music, shelf, timers, volume, weather, windows as wins};

#[tauri::command]
pub async fn music_state() -> music::MusicState {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<music::MusicService>().state.lock().unwrap().clone()
}

#[tauri::command]
pub async fn music_art() -> Option<String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<music::MusicService>().art.lock().unwrap().clone()
}

#[tauri::command]
pub async fn music_players() -> Vec<music::PlayerInfo> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<music::MusicService>().players.lock().unwrap().clone()
}

/// action : "toggle" | "next" | "prev" | "seek" (value = secondes) | "refresh"
#[tauri::command]
pub async fn music_control(action: String, value: Option<f64>) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let cmd = match action.as_str() {
        "toggle" => music::Command::Toggle,
        "next" => music::Command::Next,
        "prev" => music::Command::Prev,
        "seek" => music::Command::Seek(value.unwrap_or(0.0)),
        _ => music::Command::Refresh,
    };
    music::send(app, cmd);
}

// ---------- volume ----------

#[tauri::command]
pub async fn volume_step(delta: f32) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    volume::send(app, volume::Command::Step(delta));
}

#[tauri::command]
pub async fn volume_toggle_mute() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    volume::send(app, volume::Command::ToggleMute);
}

// ---------- minuteur et rappels ----------

#[tauri::command]
pub async fn timers_state() -> timers::TimersData {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    timers::get(app)
}

#[tauri::command]
pub async fn timer_start(duration_ms: f64, label: Option<String>) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    timers::start_timer(app, duration_ms, label.unwrap_or_default());
}

#[tauri::command]
pub async fn timer_add(ms: f64) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    timers::add_time(app, ms);
}

#[tauri::command]
pub async fn timer_cancel() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    timers::cancel_timer(app);
}

/// Crée ou met à jour un rappel (même id = mise à jour).
#[tauri::command]
pub async fn reminder_save(reminder: timers::Reminder) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    timers::update(app, |d| match d.reminders.iter_mut().find(|r| r.id == reminder.id) {
        Some(r) => *r = reminder,
        None => d.reminders.push(reminder),
    });
}

#[tauri::command]
pub async fn reminder_delete(id: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    timers::update(app, |d| d.reminders.retain(|r| r.id != id));
}

// ---------- météo et agenda ----------

#[tauri::command]
pub async fn weather_state() -> Option<weather::Weather> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<weather::WeatherService>().state.lock().unwrap().clone()
}

/// Cherche la ville, l'enregistre et rafraîchit. Vide = désactive la météo.
#[tauri::command]
pub async fn weather_set_city(city: String) -> Result<String, String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let city = city.trim().to_string();
    let location = if city.is_empty() {
        String::new()
    } else {
        tauri::async_runtime::spawn_blocking(move || weather::geocode(&city))
            .await
            .map_err(|e| e.to_string())??
    };
    let name = location.splitn(3, ';').nth(2).unwrap_or("").to_string();
    modules::set_options(app, "island", serde_json::json!({ "weatherCity": name, "weatherLocation": location }))?;
    weather::refresh(app);
    Ok(name)
}

#[tauri::command]
pub async fn calendar_events() -> Vec<calendar::Event> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<calendar::CalendarService>().events.lock().unwrap().clone()
}

#[tauri::command]
pub async fn calendar_set_url(url: String) -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let url = url.trim().to_string();
    if !url.is_empty() && !(url.starts_with("https://") || url.starts_with("webcal://") || url.starts_with("http://")) {
        return Err("Le lien doit commencer par https:// ou webcal://".into());
    }
    modules::set_options(app, "island", serde_json::json!({ "calendarUrl": url }))?;
    calendar::refresh(app);
    Ok(())
}

// ---------- presse-papiers ----------

#[tauri::command]
pub async fn clipboard_list() -> Vec<clipboard::Clip> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<clipboard::ClipboardService>().items.lock().unwrap().clone()
}

/// ocr = true : copie le texte reconnu dans l'image plutôt que l'image.
#[tauri::command]
pub async fn clipboard_copy(id: String, ocr: Option<bool>) -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    clipboard::copy(app, &id, ocr.unwrap_or(false))
}

#[tauri::command]
pub async fn clipboard_pin(id: String, pinned: bool) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    clipboard::set_pinned(app, &id, pinned);
}

#[tauri::command]
pub async fn clipboard_delete(id: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    clipboard::delete(app, &id);
}

#[tauri::command]
pub async fn clipboard_clear() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    clipboard::clear(app);
}

// ---------- étagère ----------

/// Fichiers déposés sur Petit nuage : ils vont sur l'étagère.
#[tauri::command]
pub async fn shelf_add(paths: Vec<String>) -> usize {
    let app = crate::modules::screens::app();
    let paths: Vec<std::path::PathBuf> = paths.into_iter().map(std::path::PathBuf::from).collect();
    tauri::async_runtime::spawn_blocking(move || shelf::add(app, &paths, "drop")).await.unwrap_or(0)
}

/// Nombre de touches enfoncées depuis le démarrage (Petit nuage : « Tu tapes vite ! »).
#[tauri::command]
pub fn keys_typed() -> u64 {
    crate::services::typing::count()
}

/// Secondes sans clavier ni souris.
#[tauri::command]
pub fn idle_seconds() -> u64 {
    crate::modules::screensaver::idle_secs()
}

#[tauri::command]
pub async fn shelf_list() -> Vec<shelf::ShelfItem> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<shelf::ShelfService>().items.lock().unwrap().clone()
}

#[tauri::command]
pub async fn shelf_remove(id: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    shelf::remove(app, &id);
}

#[tauri::command]
pub async fn shelf_clear() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    shelf::clear(app);
}

/// Ouvre avec l'appli par défaut (reveal = true : montre le fichier dans l'Explorateur).
#[tauri::command]
pub async fn shelf_open(id: String, reveal: Option<bool>) -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let p = shelf::path_of(app, &id).ok_or("élément introuvable")?;
    let mut cmd = std::process::Command::new("explorer");
    if reveal.unwrap_or(false) {
        cmd.arg(format!("/select,{}", p.display()));
    } else {
        cmd.arg(&p);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Glisser natif Windows : le fichier peut être déposé dans n'importe quelle appli.
#[tauri::command]
pub fn shelf_drag(window: tauri::WebviewWindow, ids: Vec<String>) -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let paths: Vec<std::path::PathBuf> = ids.iter().filter_map(|id| shelf::path_of(app, id)).collect();
    if paths.is_empty() {
        return Err("rien à glisser".into());
    }
    // Le glisser OLE doit partir du thread de l'interface.
    app.run_on_main_thread(move || {
        let preview = drag::Image::Raw(include_bytes!("../icons/64x64.png").to_vec());
        if let Err(e) = drag::start_drag(&window, drag::DragItem::Files(paths), preview, |_, _| {}, drag::Options::default()) {
            crate::config::log(&format!("glisser : {e}"));
        }
    })
    .map_err(|e| e.to_string())
}

// ---------- appareils, visualiseur, paroles ----------

#[tauri::command]
pub async fn devices_state() -> devices::DevicesState {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<devices::DevicesService>().state.lock().unwrap().clone()
}

/// Le front allume le visualiseur seulement quand il est visible (musique en lecture).
#[tauri::command]
pub fn visualizer_set(app: AppHandle, label: String, active: bool) {
    let allowed = crate::config::get(&app)
        .modules
        .get("island")
        .and_then(|m| m.options["visualizer"].as_bool())
        .unwrap_or(true);
    audio::set_active(&app, &label, active && allowed);
}

#[tauri::command]
pub async fn lyrics_find(artist: String, title: String, duration: f64) -> Result<Option<lyrics::Lyrics>, String> {
    tauri::async_runtime::spawn_blocking(move || lyrics::find(&artist, &title, duration))
        .await
        .map_err(|e| e.to_string())?
}

/// Ouvre / ferme les paroles en plein écran.
#[tauri::command]
pub async fn karaoke_toggle() -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    crate::modules::screens::on_main(app, |a| crate::karaoke::toggle(a).map_err(|e| e.to_string()))
        .unwrap_or_else(|| Err("délai dépassé".into()))
}

// ---------- favoris ----------

#[tauri::command]
pub async fn favorites_list() -> Vec<favorites::Favorite> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<favorites::FavoritesService>().items.lock().unwrap().clone()
}

/// Ouvre le sélecteur de fichiers Windows ; renvoie le nombre de favoris ajoutés.
#[tauri::command]
pub async fn favorites_pick() -> usize {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let paths = tauri::async_runtime::spawn_blocking(favorites::pick_files).await.unwrap_or_default();
    favorites::add(app, &paths)
}

#[tauri::command]
pub async fn favorites_remove(id: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    favorites::remove(app, &id);
}

#[tauri::command]
pub async fn favorites_move(id: String, delta: i32) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    favorites::move_by(app, &id, delta);
}

#[tauri::command]
pub async fn favorites_rename(id: String, name: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    favorites::rename(app, &id, &name);
}

#[tauri::command]
pub async fn favorites_launch(id: String) -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    let path = favorites::path_of(app, &id).ok_or("favori introuvable")?;
    favorites::launch(&path)
}

/// L'Island indique si un fichier déposé doit aller dans les favoris (onglet Favoris ouvert).
#[tauri::command]
pub async fn island_drop_to_favorites(on: bool) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<island::IslandState>().drop_to_favorites.store(on, std::sync::atomic::Ordering::Relaxed);
}

// ---------- Liquid Glass ----------

/// Exclut (ou non) la fenêtre appelante des captures — nécessaire pour voir derrière elle.
#[tauri::command]
pub fn glass_exclude(app: AppHandle, label: String, on: bool) {
    crate::modules::glass::set_excluded(&app, label, on);
}

/// Image de ce qu'il y a derrière la fenêtre appelante (ou une zone), en binaire (vide = inchangée).
#[tauri::command]
pub async fn glass_frame(
    label: String,
    scale: f64,
    force: bool,
    rect: Option<crate::modules::glass::Rect>,
) -> tauri::ipc::Response {
    tauri::ipc::Response::new(crate::modules::glass::frame(&label, scale, force, rect))
}

/// Journal de diagnostic depuis le front (%TEMP%\sola-os.log).
#[tauri::command]
pub async fn debug_log(message: String) {
    crate::config::log(&format!("[front] {}", message.chars().take(500).collect::<String>()));
}

// ---------- Dock ----------

#[tauri::command]
pub fn dock_set_hit_rect(app: AppHandle, label: String, rect: island::HitRect) {
    crate::modules::dock::set_hit_rect(&app, &label, rect);
}

#[tauri::command]
pub async fn win_list() -> Vec<wins::WinInfo> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<wins::WindowsService>().list.lock().unwrap().clone()
}

/// Clic sur une appli ouverte : l'active, ou la réduit si elle est déjà devant.
#[tauri::command]
pub async fn win_toggle(hwnd: String) {
    wins::toggle(&hwnd);
}

#[tauri::command]
pub async fn win_activate(hwnd: String) {
    wins::activate(&hwnd);
}

#[tauri::command]
pub async fn win_close(hwnd: String) {
    wins::close(&hwnd);
}

#[tauri::command]
pub async fn start_menu() {
    wins::start_menu();
}

#[derive(serde::Serialize)]
pub struct AppInfo {
    name: String,
    icon: Option<String>,
}

/// Nom lisible + icône (en cache) d'un exe.
#[tauri::command]
pub async fn app_info(path: String) -> AppInfo {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    tauri::async_runtime::spawn_blocking(move || AppInfo { name: wins::app_name(app, &path), icon: wins::app_icon(app, &path) })
        .await
        .unwrap_or(AppInfo { name: String::new(), icon: None })
}

#[tauri::command]
pub async fn favorites_add_path(path: String) -> usize {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    favorites::add_path(app, &path)
}

#[tauri::command]
pub async fn favorites_remove_path(exe: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    favorites::remove_path(app, &exe);
}

/// Montre un fichier dans l'Explorateur.
#[tauri::command]
pub async fn reveal_path(path: String) -> Result<(), String> {
    std::process::Command::new("explorer").arg(format!("/select,{path}")).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Réglages rapides, notifications, bureau, corbeille (le Dock remplace la barre Windows).
#[tauri::command]
pub async fn shell_action(name: String) -> Result<(), String> {
    wins::shell_action(&name)
}

/// Icône de la corbeille (en cache).
#[tauri::command]
pub async fn trash_icon() -> Option<String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    tauri::async_runtime::spawn_blocking(move || wins::app_icon(app, wins::RECYCLE_BIN)).await.ok().flatten()
}

/// Aperçus de fenêtres du Dock : où placer chaque miniature (liste vide = tout retirer).
#[tauri::command]
pub fn dock_previews(app: AppHandle, label: String, slots: Vec<crate::modules::previews::Slot>) {
    crate::modules::previews::set(&app, label, slots);
}

/// Fenêtres qui réclament l'attention (badges du Dock).
#[tauri::command]
pub async fn attention_list() -> Vec<String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    app.state::<crate::services::attention::AttentionService>().flashing.lock().unwrap().iter().cloned().collect()
}

/// Nouvel ordre des favoris (glisser-déposer dans le Dock).
#[tauri::command]
pub async fn favorites_reorder(ids: Vec<String>) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    favorites::reorder(app, &ids);
}

// ---------- Launcher ----------

#[derive(serde::Serialize)]
pub struct LauncherIndex {
    apps: Vec<crate::services::search_index::AppEntry>,
    files: Vec<crate::services::search_index::FileEntry>,
}

#[tauri::command]
pub async fn launcher_index() -> LauncherIndex {
    let app = crate::modules::screens::app();
    let idx = app.state::<crate::services::search_index::SearchIndex>();
    let apps = idx.apps.lock().unwrap().clone();
    let files = idx.files.lock().unwrap().clone();
    LauncherIndex { apps, files }
}

#[tauri::command]
pub async fn launcher_launch(id: String) -> Result<(), String> {
    crate::services::search_index::launch_app(&id)
}

/// Fichier, dossier, lien web ou page de paramètres (ms-settings:).
#[tauri::command]
pub async fn launcher_open(target: String) -> Result<(), String> {
    crate::services::search_index::open(&target)
}

#[tauri::command]
pub async fn launcher_run(command: String) -> Result<(), String> {
    crate::services::search_index::run_command(&command)
}

#[tauri::command]
pub fn launcher_hide() {
    crate::modules::launcher::hide(crate::modules::screens::app());
}

/// Icône d'une appli de shell:AppsFolder (en cache).
#[tauri::command]
pub async fn launcher_icon(id: String) -> Option<String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || wins::app_icon(app, &format!("shell:AppsFolder\\{id}"))).await.ok().flatten()
}

// ---------- Widgets ----------

/// Zones des widgets (le reste de la fenêtre laisse passer les clics vers le bureau).
#[tauri::command]
pub fn widgets_set_rects(app: AppHandle, label: String, rects: Vec<island::HitRect>) {
    crate::modules::widgets::set_rects(&app, &label, rects);
}

/// Mode édition des widgets (la fenêtre capte tous les clics).
#[tauri::command]
pub fn widgets_edit(app: AppHandle, on: bool) {
    crate::modules::widgets::set_edit(&app, on);
}

/// Fond d'écran actuel (copie lisible par le front) pour le flou « verre dépoli ».
#[tauri::command]
pub async fn wallpaper_path() -> Option<String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::services::system::wallpaper(app)).await.ok().flatten()
}

// ---------- Éditeur de thèmes ----------

#[tauri::command]
pub async fn theme_save(theme: Value, activate: bool) -> Result<String, String> {
    let app = crate::modules::screens::app();
    let id = themes::save(app, theme)?;
    if activate {
        apply_theme(app, &id);
    } else {
        themes::broadcast(app);
    }
    Ok(id)
}

#[tauri::command]
pub async fn theme_delete(id: String) -> Result<(), String> {
    themes::delete(crate::modules::screens::app(), &id)
}

#[tauri::command]
pub async fn theme_preview(theme: Value) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    themes::preview(&app, &theme);
}

#[tauri::command]
pub async fn theme_export(id: String) -> Result<String, String> {
    let app = crate::modules::screens::app();
    let path = themes::export(app, &id)?;
    let _ = std::process::Command::new("explorer").arg(format!("/select,{path}")).spawn();
    Ok(path)
}

// ---------- Barre des menus + Centre de contrôle ----------

#[tauri::command]
pub fn menubar_set_rects(app: AppHandle, label: String, rects: Vec<island::HitRect>) {
    crate::modules::menubar::set_rects(&app, &label, rects);
}

#[tauri::command]
pub fn menubar_active(app: AppHandle) -> crate::modules::menubar::ActiveApp {
    crate::modules::menubar::active(&app)
}

#[tauri::command]
pub async fn menubar_app_action(action: String) -> Result<(), String> {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    crate::modules::menubar::app_action(&app, &action)
}

#[tauri::command]
pub async fn status_get() -> crate::services::status::Status {
    tauri::async_runtime::spawn_blocking(|| {
        crate::services::winrt::com_init();
        crate::services::status::current()
    })
    .await
    .unwrap_or_default()
}

#[tauri::command]
pub async fn radio_set(kind: String, on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::services::status::set_radio(&kind, on)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn dark_set(on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::services::status::set_dark(on)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn dnd_set(on: bool) {
    crate::services::status::set_dnd(on);
}

#[tauri::command]
pub async fn brightness_get() -> Option<u8> {
    tauri::async_runtime::spawn_blocking(crate::services::status::brightness).await.ok().flatten()
}

#[tauri::command]
pub async fn brightness_set(value: u8) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::status::set_brightness(value)).await;
}

#[tauri::command]
pub async fn volume_set(level: f32) {
    let app = crate::modules::screens::app();
    volume::send(app, volume::Command::Set(level));
}

#[tauri::command]
pub fn volume_get(app: AppHandle) -> volume::VolumeState {
    *app.state::<volume::VolumeService>().state.lock().unwrap()
}

#[tauri::command]
pub async fn power_action(action: String) -> Result<(), String> {
    crate::services::status::power(&action)
}

/// Réglages › Coins actifs : bouton « Essayer ».
#[tauri::command]
pub async fn hotcorner_try(action: String) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        crate::modules::hotcorners::trigger(&action);
    });
}

// ---------- Piles du Dock ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StackEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub modified: u64,
}

#[derive(Serialize)]
pub struct Stack {
    pub path: String,
    pub name: String,
    pub items: Vec<StackEntry>,
    pub total: usize,
}

fn stack_dir(folder: &str) -> Option<(std::path::PathBuf, String)> {
    let app = crate::modules::screens::app();
    let p = app.path();
    Some(match folder {
        "downloads" => (p.download_dir().ok()?, "Téléchargements".into()),
        "documents" => (p.document_dir().ok()?, "Documents".into()),
        "desktop" => (p.desktop_dir().ok()?, "Bureau".into()),
        "pictures" => (p.picture_dir().ok()?, "Images".into()),
        other => {
            let pb = std::path::PathBuf::from(other);
            let name = pb.file_name()?.to_string_lossy().to_string();
            (pb, name)
        }
    })
}

/// Contenu d'une pile : les éléments les plus récents d'un dossier.
#[tauri::command]
pub async fn stack_list(folder: String) -> Result<Stack, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (dir, name) = stack_dir(&folder).ok_or("dossier introuvable")?;
        let mut items: Vec<StackEntry> = std::fs::read_dir(&dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .flatten()
            .filter_map(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') || n.eq_ignore_ascii_case("desktop.ini") || n.ends_with(".crdownload") || n.ends_with(".part") || n.ends_with(".tmp") {
                    return None;
                }
                let md = e.metadata().ok()?;
                let modified = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
                Some(StackEntry { path: e.path().to_string_lossy().to_string(), name: n, is_dir: md.is_dir(), modified })
            })
            .collect();
        items.sort_by_key(|b| std::cmp::Reverse(b.modified));
        let total = items.len();
        items.truncate(30);
        Ok(Stack { path: dir.to_string_lossy().to_string(), name, items, total })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Vignette (ou icône) d'un élément de pile, en cache.
#[tauri::command]
pub async fn stack_icon(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let app = crate::modules::screens::app();
        let md = std::fs::metadata(&path).ok()?;
        let stamp = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        let mut h: u64 = 1469598103934665603;
        for b in format!("{}|{stamp}", path.to_lowercase()).bytes() {
            h = (h ^ b as u64).wrapping_mul(1099511628211);
        }
        let dir = crate::config::config_dir(app).join("icons").join("stacks");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{h:016x}.png"));
        if !file.exists() {
            #[cfg(windows)]
            let png = favorites::extract_thumbnail(std::path::Path::new(&path), 128)?;
            #[cfg(not(windows))]
            let png: Vec<u8> = None?;
            std::fs::write(&file, png).ok()?;
        }
        Some(file.to_string_lossy().to_string())
    })
    .await
    .ok()
    .flatten()
}

/// Hauteur de la fenêtre de la barre des menus (agrandie seulement pendant un menu).
#[tauri::command]
pub fn menubar_set_height(app: AppHandle, label: String, height: f64) {
    crate::modules::menubar::set_height(&app, &label, height);
}

// ---------- Diagnostic ----------

/// Ouvre le journal de diagnostic (Bloc-notes ou l'éditeur par défaut).
#[tauri::command]
pub async fn open_log() -> Result<(), String> {
    crate::services::search_index::open(&crate::config::log_path().to_string_lossy())
}

/// Crée un rapport de bug (texte) dans Téléchargements et le montre dans l'Explorateur.
/// Les informations privées (lien d'agenda, ville) sont masquées.
#[tauri::command]
pub async fn bug_report() -> Result<String, String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || {
        use std::fmt::Write;
        let mut r = String::new();
        let now = chrono::Local::now();
        let _ = writeln!(r, "Rapport de bug Sola OS — {}", now.format("%Y-%m-%d %H:%M:%S"));
        let _ = writeln!(r, "Version : {}", app.package_info().version);
        // Windows : nom, version, build
        {
            use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
            if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") {
                let g = |n: &str| k.get_value::<String, _>(n).unwrap_or_default();
                let _ = writeln!(r, "Windows : {} {} (build {})", g("ProductName"), g("DisplayVersion"), g("CurrentBuild"));
            }
        }
        let mons = crate::modules::screens::monitors(app);
        let _ = writeln!(r, "Écrans : {}", mons.iter().map(|m| format!("{}x{} ×{}", m.size().width, m.size().height, m.scale_factor())).collect::<Vec<_>>().join(", "));
        // Réglages, sans les données privées
        let mut cfg = serde_json::to_value(config::get(app)).unwrap_or_default();
        if let Some(mods) = cfg.get_mut("modules").and_then(|m| m.as_object_mut()) {
            for m in mods.values_mut() {
                if let Some(o) = m.get_mut("options").and_then(|o| o.as_object_mut()) {
                    for key in ["calendarUrl", "weatherCity", "weatherLocation"] {
                        if o.get(key).and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty()) {
                            o.insert(key.into(), serde_json::Value::String("(masqué)".into()));
                        }
                    }
                }
            }
        }
        let _ = writeln!(r, "\n--- Réglages ---\n{}", serde_json::to_string_pretty(&cfg).unwrap_or_default());
        // Fin du journal (ancien + actuel)
        let mut lines: Vec<String> = Vec::new();
        for p in [std::env::temp_dir().join("sola-os.old.log"), config::log_path()] {
            if let Ok(t) = std::fs::read_to_string(&p) {
                lines.extend(t.lines().map(str::to_string));
            }
        }
        let start = lines.len().saturating_sub(500);
        let _ = writeln!(r, "\n--- Journal (500 dernières lignes) ---\n{}", lines[start..].join("\n"));

        let dir = app.path().download_dir().map_err(|e| e.to_string())?;
        let path = dir.join(format!("sola-os-rapport-{}.txt", now.format("%Y%m%d-%H%M")));
        std::fs::write(&path, r).map_err(|e| e.to_string())?;
        let shown = path.to_string_lossy().to_string();
        let _ = std::process::Command::new("explorer").arg(format!("/select,{shown}")).spawn();
        Ok(shown)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------- Mises à jour ----------

#[tauri::command]
pub async fn update_check() -> Result<crate::services::updates::UpdateInfo, String> {
    crate::services::updates::check(crate::modules::screens::app()).await
}

#[tauri::command]
pub async fn update_install() -> Result<(), String> {
    crate::services::updates::install(crate::modules::screens::app()).await
}

// ---------- Centre de notifications ----------

#[tauri::command]
pub fn notif_center_list() -> Vec<crate::services::notifications::CenterItem> {
    crate::services::notifications::center_list()
}

#[tauri::command]
pub fn notif_center_remove(id: Option<u32>) {
    crate::services::notifications::center_remove(id);
}

// ---------- Menus de l'appli (barre des menus) ----------
// Asynchrones : la lecture peut attendre l'appli (jusqu'à ~300 ms), jamais sur le thread de l'interface.

#[tauri::command]
pub async fn appmenu_list(hwnd: String) -> crate::services::appmenu::AppMenus {
    tauri::async_runtime::spawn_blocking(move || crate::services::appmenu::list(&hwnd)).await.unwrap_or_default()
}

#[tauri::command]
pub async fn appmenu_sub(hwnd: String, index: u32) -> Vec<crate::services::appmenu::MenuEntry> {
    tauri::async_runtime::spawn_blocking(move || crate::services::appmenu::submenu(&hwnd, index)).await.unwrap_or_default()
}

#[tauri::command]
pub async fn appmenu_run(hwnd: String, id: u32) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::appmenu::run(&hwnd, id)).await;
}

#[tauri::command]
pub async fn appmenu_open(hwnd: String, title: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::appmenu::open_uia(&hwnd, &title)).await;
}

// ---------- Couleur d'accent ----------

/// "windows" ou "theme".
#[tauri::command]
pub fn accent_get() -> String {
    crate::config::get(crate::modules::screens::app()).accent
}

#[tauri::command]
pub fn accent_set(source: String) {
    let app = crate::modules::screens::app();
    const OK: [&str; 11] = ["windows", "theme", "wallpaper", "blue", "purple", "pink", "red", "orange", "yellow", "green", "graphite"];
    let source = if OK.contains(&source.as_str()) { source.as_str() } else { "windows" };
    crate::config::update(app, |c| c.accent = source.to_string());
    crate::themes::broadcast(app);
}

// ---------- Apparence qui suit le soleil ----------

#[tauri::command]
pub async fn appearance_get() -> serde_json::Value {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::services::appearance::info(app)).await.unwrap_or_default()
}

#[tauri::command]
pub async fn appearance_set(patch: serde_json::Value) {
    let app = crate::modules::screens::app();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::appearance::set(app, &patch)).await;
}

/// Aperçu d'un fond dynamique (data URL), au moment présent ou à une hauteur du soleil donnée.
#[tauri::command]
pub async fn wallpaper_preview(style: String, elevation: Option<f64>) -> Option<String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::services::appearance::preview(app, &style, elevation)).await.ok().flatten()
}

/// Éditeur de thème : choisir une image de fond (renvoyée en data URL, 25 Mo au plus).
#[tauri::command]
pub async fn theme_pick_wallpaper() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        use base64::Engine;
        let Some(p) = crate::services::favorites::pick("Fond d'écran du thème", Some(("Images", "*.jpg;*.jpeg;*.png;*.webp")), false) else { return Ok(None) };
        let bytes = std::fs::read(&p).map_err(|e| e.to_string())?;
        if bytes.len() > 25 << 20 {
            return Err("image trop lourde (25 Mo au plus)".into());
        }
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mime = match ext.as_str() {
            "png" => "image/png",
            "webp" => "image/webp",
            _ => "image/jpeg",
        };
        Ok(Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Éditeur de thème : choisir un dossier d'icônes (PNG nommés comme l'appli : discord.png, steam.png…).
#[tauri::command]
pub async fn theme_pick_icons() -> Result<Option<serde_json::Map<String, serde_json::Value>>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        use base64::Engine;
        let Some(dir) = crate::services::favorites::pick("Dossier d'icônes (fichiers PNG au nom de l'appli)", None, true) else { return Ok(None) };
        let mut out = serde_json::Map::new();
        for e in std::fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")) || e.metadata().map(|m| m.len() > 2 << 20).unwrap_or(true) {
                continue;
            }
            let key = crate::themes::icon_key(&p.file_stem().unwrap_or_default().to_string_lossy());
            if key.is_empty() || out.len() >= 300 {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p) {
                out.insert(key, serde_json::Value::String(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))));
            }
        }
        if out.is_empty() {
            return Err("aucune icône PNG dans ce dossier".into());
        }
        Ok(Some(out))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------- Animations ----------

/// "normal", "fast" ou "reduced".
#[tauri::command]
pub fn motion_get() -> String {
    crate::config::get(crate::modules::screens::app()).motion
}

#[tauri::command]
pub fn motion_set(value: String) {
    let app = crate::modules::screens::app();
    let v = if value == "fast" || value == "reduced" { value } else { "normal".into() };
    crate::config::update(app, |c| c.motion = v);
    crate::themes::broadcast(app);
}

// ---------- Icônes harmonisées ----------

/// Icône à afficher pour une icône en cache (version en carré arrondi si le réglage est actif).
#[tauri::command]
pub async fn icon_present(path: String) -> String {
    tauri::async_runtime::spawn_blocking(move || crate::services::iconshape::present(&path)).await.unwrap_or_default()
}

#[tauri::command]
pub fn icons_get() -> String {
    crate::config::get(crate::modules::screens::app()).icons
}

#[tauri::command]
pub fn icons_set(value: String) {
    let app = crate::modules::screens::app();
    let v = if value == "original" { "original" } else { "uniform" };
    crate::config::update(app, |c| c.icons = v.to_string());
    crate::themes::broadcast(app);
}

// ---------- Launchpad ----------

/// Asynchrone exprès : une commande « normale » s'exécute SUR le thread principal, et y créer la
/// fenêtre du Launchpad (première ouverture) bloquait Sola OS pour de bon (barre, Dock… figés).
#[tauri::command]
pub async fn launchpad_toggle() {
    let app = crate::modules::screens::app();
    crate::modules::screens::on_main(app, crate::modules::launchpad::toggle);
}

#[tauri::command]
pub fn launchpad_hide() {
    crate::modules::launchpad::hide(crate::modules::screens::app());
}

// ---------- Rangement des fenêtres ----------

#[tauri::command]
pub async fn snap_apply(action: String) {
    crate::modules::snap::apply(&action);
}

// ---------- Captures d'écran ----------

/// Rectangle choisi (pixels réels de l'écran figé).
#[tauri::command]
pub fn shot_finish(x: u32, y: u32, w: u32, h: u32) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    crate::services::screenshot::finish(&app, x, y, w, h);
}

#[tauri::command]
pub fn shot_cancel() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    crate::services::screenshot::cancel(&app);
}

#[tauri::command]
pub async fn shot_open(path: String) -> Result<(), String> {
    crate::services::screenshot::hide_thumb(crate::modules::screens::app());
    crate::services::search_index::open(&path)
}

#[tauri::command]
pub fn shot_hide_thumb() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    crate::services::screenshot::hide_thumb(&app);
}

/// Glisser la vignette vers une appli (glisser natif, comme un fichier de l'Explorateur).
#[tauri::command]
pub fn shot_drag(window: tauri::WebviewWindow, path: String) -> Result<(), String> {
    let app = crate::modules::screens::app();
    app.run_on_main_thread(move || {
        let p = std::path::PathBuf::from(&path);
        let preview = drag::Image::File(p.clone());
        if let Err(e) = drag::start_drag(&window, drag::DragItem::Files(vec![p]), preview, |_, _| {}, drag::Options::default()) {
            crate::config::log(&format!("glisser : {e}"));
        }
    })
    .map_err(|e| e.to_string())
}

// ---------- Mission Control ----------

/// Cases des aperçus en direct (px logiques dans la fenêtre de Mission Control).
#[tauri::command]
pub fn mission_slots(app: AppHandle, slots: Vec<crate::modules::previews::Slot>) {
    crate::modules::previews::set_in(&app, crate::modules::window_label("mission"), slots);
}

#[tauri::command]
pub fn mission_hide() {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    crate::modules::mission::hide(&app);
}

/// Fenêtre choisie : on ferme Mission Control et on la passe au premier plan.
#[tauri::command]
pub fn mission_activate(hwnd: String) {
    let app = crate::modules::screens::app(); // emprunté, jamais copié hors du thread principal
    crate::modules::mission::hide(&app);
    crate::services::windows::activate(&hwnd);
}

// ---------- Bureaux (Spaces) ----------

#[tauri::command]
pub async fn desktops_get() -> crate::services::desktops::Desktops {
    let app = crate::modules::screens::app();
    let screen = *crate::modules::mission::SCREEN.lock().unwrap();
    tauri::async_runtime::spawn_blocking(move || crate::services::desktops::get(app, screen)).await.unwrap()
}

/// Bureau choisi : Mission Control est déjà refermé, on y va.
#[tauri::command]
pub async fn desktops_switch(index: usize) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::desktops::switch_to(index)).await;
}

/// Ajout (+) ou suppression (×) sans quitter Mission Control, qui reprend ensuite le focus.
#[tauri::command]
pub async fn desktops_edit(add: bool, index: usize) {
    use std::sync::atomic::Ordering;
    crate::modules::mission::BUSY.store(true, Ordering::SeqCst);
    let _ = tauri::async_runtime::spawn_blocking(move || {
        if add {
            crate::services::desktops::add();
        } else {
            crate::services::desktops::remove(index);
        }
        std::thread::sleep(std::time::Duration::from_millis(350));
    })
    .await;
    let app = crate::modules::screens::app();
    crate::modules::screens::on_main(app, |app| {
        use tauri::Manager;
        if let Some(w) = app.get_webview_window(&crate::modules::window_label("mission")) {
            let _ = w.set_focus();
        }
    });
    crate::modules::mission::BUSY.store(false, Ordering::SeqCst);
}

/// Nouvelle version repérée en arrière-plan (pour le bouton de la barre des menus).
#[tauri::command]
pub fn update_available() -> Option<String> {
    crate::services::updates::available()
}

/// Alt+Tab : aperçu en direct de la fenêtre de l'appli sélectionnée.
#[tauri::command]
pub fn switcher_preview(app: AppHandle, slots: Vec<crate::modules::previews::Slot>) {
    crate::modules::previews::set_in(&app, crate::modules::window_label("switcher"), slots);
}

/// Alt+Tab : croix ✕ (fermer la fenêtre de l'appli n° index) et clic sur une icône.
#[tauri::command]
pub fn switcher_close(index: usize) {
    crate::modules::switcher::close_at(index);
}

#[tauri::command]
pub fn switcher_pick(index: usize) {
    crate::modules::switcher::pick_at(index);
}

// ---------- Réglages sur une page précise ----------

#[tauri::command]
pub async fn open_settings_page(page: String) {
    crate::settings::open_page(crate::modules::screens::app(), page);
}

#[tauri::command]
pub fn settings_take_page() -> Option<String> {
    crate::settings::take_page()
}

#[tauri::command]
pub async fn screensaver_preview() {
    crate::modules::screensaver::preview(crate::modules::screens::app());
}

// ---------- Centre de contrôle détaillé ----------

#[tauri::command]
pub async fn wifi_list(scan: bool) -> Result<Vec<crate::services::cc::WifiNetwork>, String> {
    tauri::async_runtime::spawn_blocking(move || crate::services::cc::wifi_list(scan)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn wifi_connect(ssid: String, password: Option<String>) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || crate::services::cc::wifi_connect(&ssid, password)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn wifi_disconnect() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(crate::services::cc::wifi_disconnect).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn bt_paired() -> Vec<crate::services::devices::Paired> {
    tauri::async_runtime::spawn_blocking(crate::services::devices::paired).await.unwrap_or_default()
}

#[tauri::command]
pub async fn night_light_get() -> Option<bool> {
    tauri::async_runtime::spawn_blocking(crate::services::cc::night_light).await.ok().flatten()
}

#[tauri::command]
pub async fn night_light_set(on: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::services::cc::set_night_light(on)).await.map_err(|e| e.to_string())?
}

// ---------- Effet génie ----------

#[derive(serde::Deserialize)]
pub struct GenieShot {
    path: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

#[tauri::command]
pub async fn genie_play(shot: GenieShot, label: String, icon: [f64; 4]) {
    let s = crate::modules::genie::Shot { path: shot.path, x: shot.x, y: shot.y, w: shot.w, h: shot.h };
    crate::modules::genie::play(crate::modules::screens::app(), s, label, icon);
}

#[tauri::command]
pub async fn genie_done() {
    crate::modules::genie::done(crate::modules::screens::app());
}

// ---------- Menus Batterie et Réseau détaillés ----------

#[tauri::command]
pub async fn net_details() -> crate::services::details::NetDetails {
    tauri::async_runtime::spawn_blocking(crate::services::details::net).await.unwrap_or_default()
}

#[tauri::command]
pub async fn battery_details() -> crate::services::details::BatteryDetails {
    tauri::async_runtime::spawn_blocking(crate::services::details::battery).await.unwrap_or_default()
}

// ---------- Modes Concentration ----------

#[tauri::command]
pub fn focus_set(mode: String) {
    crate::services::status::set_focus(&mode);
}

#[tauri::command]
pub fn focus_allow_get() -> std::collections::BTreeMap<String, Vec<String>> {
    crate::config::get(crate::modules::screens::app()).focus_allow
}

#[tauri::command]
pub fn focus_allow_set(mode: String, apps: Vec<String>) {
    let apps: Vec<String> = apps.into_iter().map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect();
    crate::config::update(crate::modules::screens::app(), |c| {
        c.focus_allow.insert(mode, apps);
    });
}

// ---------- Appels et ouverture depuis l'Island ----------

#[tauri::command]
pub async fn activity_open(target: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::calls::open_target(&target)).await;
}

#[tauri::command]
pub async fn mic_mute_toggle() -> Option<bool> {
    tauri::async_runtime::spawn_blocking(crate::services::calls::toggle_mic).await.ok().flatten()
}

// ---------- Applis en arrière-plan (barre des menus) ----------

#[tauri::command]
pub async fn tray_apps() -> Vec<crate::services::trayapps::TrayApp> {
    tauri::async_runtime::spawn_blocking(crate::services::trayapps::list).await.unwrap_or_default()
}

#[tauri::command]
pub async fn tray_open(path: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::trayapps::open(&path)).await;
}

#[tauri::command]
pub async fn systray_list() -> Vec<crate::services::systray::TrayIcon> {
    tauri::async_runtime::spawn_blocking(crate::services::systray::list).await.unwrap_or_default()
}

/// Clic sur une icône de la zone de notification : « left », « double » ou « right » (menu de l'appli).
#[tauri::command]
pub async fn systray_click(id: String, button: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::systray::click(&id, &button)).await;
}

#[tauri::command]
pub async fn tray_quit(path: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::trayapps::quit(&path)).await;
}

// ---------- Boutons façon Mac ----------

#[tauri::command]
pub async fn lights_action(kind: String) {
    crate::modules::lights::action(&kind);
}

/// Capture de zone en attente (voir screenshot::pending).
#[tauri::command]
pub fn shot_pending() -> Option<(String, i64)> {
    crate::services::screenshot::pending()
}

/// Vignette de capture pas encore affichée (première capture).
#[tauri::command]
pub fn shot_thumb_pending() -> Option<crate::services::screenshot::Thumb> {
    crate::services::screenshot::thumb_pending()
}

/// Dernière couleur des boutons façon Mac (la page la demande à son chargement).
#[tauri::command]
pub fn lights_state() -> Option<crate::modules::lights::Show> {
    crate::modules::lights::last()
}

// ---------- Auto-réparation et mode jeu ----------

/// Signe de vie d'une page (toutes les 4 s) : voir services::watchdog.
#[tauri::command]
pub fn page_alive(window: tauri::Window) {
    crate::services::watchdog::alive(window.label());
}

#[tauri::command]
pub fn game_mode_get() -> bool {
    crate::config::get(crate::modules::screens::app()).game_mode
}

#[tauri::command]
pub fn game_mode_set(on: bool) {
    crate::config::update(crate::modules::screens::app(), |c| c.game_mode = on);
}

#[tauri::command]
pub fn game_active() -> bool {
    crate::services::watchdog::game()
}

// ---------- À propos de ce PC ----------

#[tauri::command]
pub async fn about_open() {
    let app = crate::modules::screens::app();
    crate::modules::screens::on_main(app, crate::modules::about::open);
}

#[tauri::command]
pub async fn pc_info() -> crate::services::pcinfo::PcInfo {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::services::pcinfo::collect(app)).await.unwrap_or_default()
}

// ---------- Bannières de notification ----------

#[tauri::command]
pub async fn banner_layout(height: f64) {
    let app = crate::modules::screens::app();
    crate::modules::screens::on_main(app, move |app| crate::modules::banner::layout(app, height));
}

#[tauri::command]
pub fn banner_pending() -> Vec<crate::modules::banner::Banner> {
    crate::modules::banner::take_pending()
}

// ---------- Aperçu rapide ----------

#[tauri::command]
pub fn quicklook_pending() -> Option<crate::services::quicklook::Preview> {
    crate::services::quicklook::pending()
}

#[tauri::command]
pub async fn quicklook_hide() {
    let app = crate::modules::screens::app();
    crate::modules::screens::on_main(app, crate::modules::quicklook::hide);
}

#[tauri::command]
pub fn quicklook_get() -> bool {
    crate::config::get(crate::modules::screens::app()).quick_look
}

#[tauri::command]
pub fn quicklook_set(on: bool) {
    crate::config::update(crate::modules::screens::app(), |c| c.quick_look = on);
    crate::services::quicklook::sync(on);
}

// ---------- Écran de verrouillage Sola ----------

/// Glissé vers le haut sur le rideau : Windows verrouille pour de vrai.
#[tauri::command]
pub async fn lock_unlock() {
    let app = crate::modules::screens::app();
    crate::modules::lockscreen::unlock(app);
}

#[tauri::command]
pub fn lock_screen_get() -> bool {
    crate::config::get(crate::modules::screens::app()).lock_screen
}

#[tauri::command]
pub fn lock_screen_set(on: bool) {
    crate::config::update(crate::modules::screens::app(), |c| c.lock_screen = on);
}

// ---------- Horloges, lecteur, album et lueur (« scène ») ----------

#[tauri::command]
pub fn stage_get() -> serde_json::Value {
    crate::modules::stage::get(crate::modules::screens::app())
}

#[tauri::command]
pub async fn stage_set(patch: serde_json::Value) {
    let app = crate::modules::screens::app();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::modules::stage::set(app, &patch)).await;
}

#[tauri::command]
pub async fn displays_list() -> Vec<crate::modules::stage::Display> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::modules::stage::displays(app)).await.unwrap_or_default()
}

/// La page de la lueur se montre (musique en cours) ou se cache.
#[tauri::command]
pub async fn glow_visible(window: tauri::Window, on: bool) {
    let app = crate::modules::screens::app();
    let label = window.label().to_string();
    crate::modules::screens::on_main(app, move |app| crate::modules::stage::glow_visible(app, &label, on));
}

// ---------- Barre des menus : clavier, Rechercher, Vue des tâches ----------

#[tauri::command]
pub fn keyboard_get() -> crate::services::keyboard::Keyboard {
    crate::services::keyboard::current()
}

#[tauri::command]
pub fn keyboard_next() {
    crate::services::keyboard::next();
}

#[tauri::command]
pub fn taskbar_buttons() -> crate::services::keyboard::TaskbarButtons {
    crate::services::keyboard::taskbar_buttons()
}

// ---------- Listes de raccourcis du Dock (clic droit) ----------

/// Thread COM « STA » dédié : les interfaces du shell l'exigent.
#[cfg(windows)]
fn on_sta<R: Send + 'static>(f: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    std::thread::spawn(move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let r = f();
        windows::Win32::System::Com::CoUninitialize();
        r
    })
    .join()
    .ok()
}

#[tauri::command]
pub async fn dock_jumplist(exe: String, hwnds: Vec<String>) -> serde_json::Value {
    #[cfg(windows)]
    {
        let wins: Vec<isize> = hwnds.iter().filter_map(|h| h.parse().ok()).collect();
        let groups = tauri::async_runtime::spawn_blocking(move || on_sta(move || crate::services::jumplist::for_dock_item(&exe, &wins)).unwrap_or_default())
            .await
            .unwrap_or_default();
        return serde_json::to_value(groups).unwrap_or_default();
    }
    #[cfg(not(windows))]
    {
        let _ = (exe, hwnds);
        serde_json::Value::Array(vec![])
    }
}

#[tauri::command]
pub async fn dock_jumplist_open(target: serde_json::Value, program: Option<String>) -> Result<(), String> {
    #[cfg(windows)]
    {
        let target: crate::services::jumplist::Target = serde_json::from_value(target).map_err(|e| e.to_string())?;
        return tauri::async_runtime::spawn_blocking(move || {
            on_sta(move || crate::services::jumplist::open(&target, program.as_deref()).map_err(|e| e.to_string())).unwrap_or(Err("échec".into()))
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let _ = (target, program);
        Ok(())
    }
}

// ---------- Recopie de l'iPhone (récepteur AirPlay) ----------

#[tauri::command]
pub fn iphone_get() -> crate::services::iphone::IphoneState {
    crate::services::iphone::state()
}

#[tauri::command]
pub async fn iphone_set(on: bool) -> Result<(), String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::services::iphone::set(&app, on)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn iphone_attach(channel: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>) {
    crate::services::iphone::attach(channel);
}

#[tauri::command]
pub fn iphone_disconnect() {
    crate::services::iphone::disconnect(&crate::modules::screens::app());
}

// ---------- Sola Launcher (jeux) ----------

/// Ouvre la fenêtre du Sola Launcher (active le module s'il était éteint).
#[tauri::command]
pub async fn games_open() {
    games_show(crate::modules::screens::app());
}

/// Ouvre le Launcher sur un onglet (library, stats, boost, settings…).
pub fn games_show_page(app: &AppHandle, page: &str) {
    games_show(app);
    if !page.is_empty() {
        use tauri::Emitter;
        let _ = app.emit_to(crate::modules::window_label(crate::modules::games::ID).as_str(), "games://page", page.to_string());
    }
}

/// Hors du thread de l'interface.
pub fn games_show(app: &AppHandle) {
    let on = config::get(app).modules.get(crate::modules::games::ID).is_some_and(|m| m.enabled);
    if !on {
        let _ = modules::set_enabled(app, crate::modules::games::ID, true);
    }
    crate::modules::screens::on_main(app, crate::modules::games::show);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesSnapshot {
    games: Vec<crate::services::games::GameView>,
    running: Option<String>,
    running_since: Option<i64>,
    boost: crate::services::games::boost::BoostState,
}

#[tauri::command]
pub async fn games_list() -> GamesSnapshot {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || GamesSnapshot {
        games: crate::services::games::views(app),
        running: crate::services::games::tracker::current(),
        running_since: crate::services::games::tracker::started(),
        boost: crate::services::games::boost::state(),
    })
    .await
    .unwrap_or(GamesSnapshot { games: vec![], running: None, running_since: None, boost: Default::default() })
}

#[tauri::command]
pub async fn games_rescan() {
    let app = crate::modules::screens::app();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::games::rescan(app)).await;
}

#[tauri::command]
pub async fn games_launch(id: String) -> Result<(), String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::services::games::launch(app, &id)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn games_set(id: String, favorite: Option<bool>, hidden: Option<bool>) {
    crate::services::games::set_flag(crate::modules::screens::app(), &id, favorite, hidden);
}

#[tauri::command]
pub async fn games_add() -> Option<String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || crate::services::games::add_custom(app)).await.ok().flatten()
}

#[tauri::command]
pub async fn games_remove(id: String) {
    let app = crate::modules::screens::app();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::games::remove_custom(app, &id)).await;
}

#[tauri::command]
pub async fn games_rename(id: String, name: String) {
    let app = crate::modules::screens::app();
    let _ = tauri::async_runtime::spawn_blocking(move || crate::services::games::rename(app, &id, &name)).await;
}

#[tauri::command]
pub fn games_stats() -> crate::services::games::Stats {
    crate::services::games::stats(crate::modules::screens::app())
}

/// Icône de l'exe d'un jeu (fichier PNG en cache).
#[tauri::command]
pub async fn games_icon(path: String) -> Option<String> {
    let app = crate::modules::screens::app();
    tauri::async_runtime::spawn_blocking(move || wins::app_icon(app, &path)).await.ok().flatten()
}

/// Dossier du jeu dans l'Explorateur.
#[tauri::command]
pub fn games_folder(id: String) -> Result<(), String> {
    let g = crate::services::games::games().into_iter().find(|g| g.id == id).ok_or("Jeu introuvable")?;
    if g.dir.is_empty() {
        return Err("Dossier inconnu".into());
    }
    crate::services::games::shell_open(&g.dir, "", "")
}
