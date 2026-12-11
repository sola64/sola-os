//! Services de fond partagés par les modules (portés de NotchIsland).
//! Ils tournent même quand l'Island est masquée, et poussent leurs « activités » vers elle.
//!
//! Lot 1 : musique, volume, minuteurs et rappels.
//! Lot 2 : météo, agenda, presse-papiers (+ OCR), étagère (+ téléchargements).
//! Lot 3 : caméra / micro, batteries (Bluetooth, DualSense), visualiseur audio, paroles.
//! Lot 4 : favoris (assistant Gemini et mini-navigateur volontairement non portés).

pub mod appearance;
pub mod pcinfo;
pub mod keyboard;
pub mod usbbattery;
pub mod iphone;
pub mod typing;
pub mod iphone_audio;
pub mod desktops;
mod fp_tables;
#[cfg(windows)]
pub mod jumplist;
pub mod quicklook;
pub mod attention;
pub mod audio;
pub mod calendar;
pub mod cc;
pub mod watchdog;
pub mod systray;
pub mod trayapps;
pub mod live;
pub mod calls;
pub mod details;
pub mod iconshape;
pub mod devices;
pub mod favorites;
pub mod games;
pub mod lyrics;
pub mod clipboard;
pub mod music;
pub mod notifications;
pub mod search_index;
pub mod shelf;
pub mod status;
pub mod system;
pub mod timers;
pub mod updates;
pub mod appmenu;
pub mod resume;
pub mod screenshot;
pub mod volume;
pub mod weather;
pub mod windows;
pub mod winevents;
pub mod winrt;

use tauri::{AppHandle, Manager};

pub fn init(app: &AppHandle) {
    app.manage(music::MusicService::default());
    app.manage(volume::VolumeService::default());
    app.manage(timers::TimersService::default());
    app.manage(weather::WeatherService::default());
    app.manage(calendar::CalendarService::default());
    app.manage(clipboard::ClipboardService::default());
    app.manage(shelf::ShelfService::default());
    app.manage(devices::DevicesService::default());
    app.manage(audio::AudioService::default());
    app.manage(favorites::FavoritesService::default());
    app.manage(windows::WindowsService::default());
    app.manage(attention::AttentionService::default());
    app.manage(search_index::SearchIndex::default());
    music::start(app);
    volume::start(app);
    timers::start(app);
    weather::start(app);
    calendar::start(app);
    clipboard::start(app);
    shelf::start(app);
    devices::start(app);
    audio::start(app);
    favorites::start(app);
    windows::start(app);
    attention::start(app);
    search_index::start(app);
    system::start(app);
    status::start(app);
    notifications::start(app);
    winevents::start();
    typing::start();
    updates::start();
    resume::start();
    live::start(app);
    watchdog::start();
    screenshot::start(app);
    appearance::start(app);
    quicklook::sync(crate::config::get(app).quick_look);
    iphone::init(app);
}
