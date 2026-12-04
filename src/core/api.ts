// Pont typé vers le backend Rust.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

/** Nom de CETTE fenêtre (une Island / un Dock par écran) : envoyé avec les commandes fréquentes. */
export const WINDOW_LABEL = getCurrentWindow().label;

export interface Theme {
  id: string;
  name: string;
  author?: string;
  /** Fond d'écran du thème : dynamique (« dunes »…) ou image (data URL, ou « asset:<id>/fichier »). */
  wallpaper?: { dynamic?: string; image?: string } | null;
  /** Icônes d'applis du thème : nom de l'exe en minuscules → image. */
  appIcons?: Record<string, string>;
  description?: string;
  colors: {
    window: string;
    surface: string;
    surfaceRaised: string;
    surfaceHover: string;
    border: string;
    text: string;
    textMuted: string;
    accent: string;
    accent2: string;
    danger: string;
    shadow: string;
  };
  blur: { material: "acrylic" | "mica" | "none"; amount: number };
  radius: { small: number; medium: number; large: number; island: number };
  animation: { speed: number; stiffness: number; damping: number; reduced?: boolean };
  /** "uniform" (icônes en carré arrondi) ou "original". */
  icons?: string;
  font: { family: string; mono: string; weight: number; size: number };
}

export interface ModuleInfo<O = Record<string, unknown>> {
  id: string;
  name: string;
  description: string;
  icon: string;
  available: boolean;
  /** false = module interne, absent de la grille (moteur NotchIsland). */
  listed: boolean;
  enabled: boolean;
  /** Activé mais masqué (l'Island quand NotchIsland la remplace). */
  suppressed: boolean;
  options: O;
}

export interface NotchStatus {
  installed: boolean;
  running: boolean;
  ownAutostart: boolean;
  exePath: string;
  /** Module activé mais NotchIsland ne tourne pas (planté ou fermé). */
  stopped: boolean;
}

export interface Snapshot {
  version: string;
  theme: string;
  themes: Theme[];
  modules: ModuleInfo[];
  autostart: boolean;
  themesDir: string;
}

export interface MusicState {
  hasSession: boolean;
  playing: boolean;
  title: string;
  artist: string;
  appId: string;
  appName: string;
  position: number;
  duration: number;
  updatedAt: number;
  artVersion: number;
  canSeek: boolean;
}

export interface PlayerInfo {
  appId: string;
  name: string;
}

export interface Reminder {
  id: string;
  time: string;
  label: string;
  days: number[];
  enabled: boolean;
  lastFired?: string;
}

export interface TimersData {
  timer: { endsAt: number; durationMs: number; label: string } | null;
  reminders: Reminder[];
}

export interface Weather {
  place: string;
  temperature: number;
  code: number;
  isDay: boolean;
  days: { date: string; max: number; min: number; code: number }[];
}

export interface CalendarEvent {
  title: string;
  start: number;
  end: number;
  allDay: boolean;
  location: string;
}

export interface Clip {
  id: string;
  kind: "text" | "link" | "image";
  text: string;
  image: string | null;
  thumb: string | null;
  width: number;
  height: number;
  ocr: string | null;
  pinned: boolean;
  at: number;
}

export interface ShelfItem {
  id: string;
  path: string;
  name: string;
  ext: string;
  size: number;
  isDir: boolean;
  at: number;
  source: string;
}

export interface DevicesState {
  camera: string[];
  microphone: string[];
  batteries: { id: string; name: string; level: number; kind: "bluetooth" | "dualsense" }[];
}

export interface LyricsData {
  synced: string;
  plain: string;
  instrumental: boolean;
}

export interface Favorite {
  id: string;
  name: string;
  path: string;
  icon: string | null;
  /** Exe visé (cible du raccourci) : relie le favori à ses fenêtres dans le Dock. */
  target?: string | null;
}

export const EVENTS = {
  theme: "sola://theme",
  config: "sola://config",
  moduleOptions: "sola://module-options",
  islandHover: "island://hover",
  islandFullscreen: "island://fullscreen",
  islandActivity: "island://activity",
  islandActivityEnd: "island://activity-end",
  notchStatus: "sola://notch-status",
  music: "sola://music",
  musicArt: "sola://music-art",
  volume: "sola://volume",
  timers: "sola://timers",
  weather: "sola://weather",
  calendar: "sola://calendar",
  clipboard: "sola://clipboard",
  shelf: "sola://shelf",
  islandDrag: "island://drag",
  devices: "sola://devices",
  spectrum: "sola://spectrum",
  favorites: "sola://favorites",
} as const;

export const api = {
  snapshot: () => invoke<Snapshot>("get_snapshot"),
  theme: () => invoke<Theme>("get_theme"),
  setTheme: (id: string) => invoke<void>("set_theme", { id }),
  setModuleEnabled: (id: string, enabled: boolean) =>
    invoke<void>("set_module_enabled", { id, enabled }),
  moduleOptions: <O>(id: string) => invoke<O>("get_module_options", { id }),
  setModuleOptions: <O>(id: string, options: Partial<O>) =>
    invoke<O>("set_module_options", { id, options }),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  openThemesFolder: () => invoke<void>("open_themes_folder"),
  reloadThemes: () => invoke<void>("reload_themes"),
  themeSave: (theme: Theme, activate: boolean) => invoke<string>("theme_save", { theme, activate }),
  themeDelete: (id: string) => invoke<void>("theme_delete", { id }),
  themePreview: (theme: Theme) => invoke<void>("theme_preview", { theme }),
  themeExport: (id: string) => invoke<string>("theme_export", { id }),
  openSettings: () => invoke<void>("open_settings"),
  quit: () => invoke<void>("quit_app"),
  notchStatus: () => invoke<NotchStatus>("notch_status"),
  notchOpenSettings: () => invoke<void>("notch_open_settings"),
  notchSetOwnAutostart: (enabled: boolean) =>
    invoke<boolean>("notch_set_own_autostart", { enabled }),
  islandPushActivity: (activity: {
    id: string;
    kind: "alert" | "volume" | "device" | "notification" | "timer" | "music";
    title: string;
    subtitle?: string;
    hint?: string;
    icon?: string;
    accent?: string | null;
    progress?: number | null;
    endsAt?: number | null;
    durationMs?: number | null;
  }) => invoke<void>("island_push_activity", { activity }),
  islandEndActivity: (id: string) => invoke<void>("island_end_activity", { id }),
  musicState: () => invoke<MusicState>("music_state"),
  musicArt: () => invoke<string | null>("music_art"),
  musicPlayers: () => invoke<PlayerInfo[]>("music_players"),
  musicControl: (action: "toggle" | "next" | "prev" | "seek" | "refresh", value?: number) =>
    invoke<void>("music_control", { action, value }),
  volumeStep: (delta: number) => invoke<void>("volume_step", { delta }),
  volumeToggleMute: () => invoke<void>("volume_toggle_mute"),
  timersState: () => invoke<TimersData>("timers_state"),
  timerStart: (durationMs: number, label?: string) => invoke<void>("timer_start", { durationMs, label }),
  timerAdd: (ms: number) => invoke<void>("timer_add", { ms }),
  timerCancel: () => invoke<void>("timer_cancel"),
  reminderSave: (reminder: Reminder) => invoke<void>("reminder_save", { reminder }),
  reminderDelete: (id: string) => invoke<void>("reminder_delete", { id }),
  weatherState: () => invoke<Weather | null>("weather_state"),
  weatherSetCity: (city: string) => invoke<string>("weather_set_city", { city }),
  calendarEvents: () => invoke<CalendarEvent[]>("calendar_events"),
  calendarSetUrl: (url: string) => invoke<void>("calendar_set_url", { url }),
  clipboardList: () => invoke<Clip[]>("clipboard_list"),
  clipboardCopy: (id: string, ocr = false) => invoke<void>("clipboard_copy", { id, ocr }),
  clipboardPin: (id: string, pinned: boolean) => invoke<void>("clipboard_pin", { id, pinned }),
  clipboardDelete: (id: string) => invoke<void>("clipboard_delete", { id }),
  clipboardClear: () => invoke<void>("clipboard_clear"),
  shelfList: () => invoke<ShelfItem[]>("shelf_list"),
  shelfRemove: (id: string) => invoke<void>("shelf_remove", { id }),
  shelfClear: () => invoke<void>("shelf_clear"),
  shelfOpen: (id: string, reveal = false) => invoke<void>("shelf_open", { id, reveal }),
  shelfDrag: (ids: string[]) => invoke<void>("shelf_drag", { ids }),
  devicesState: () => invoke<DevicesState>("devices_state"),
  visualizerSet: (active: boolean) => invoke<void>("visualizer_set", { label: WINDOW_LABEL, active }),
  lyricsFind: (artist: string, title: string, duration: number) =>
    invoke<LyricsData | null>("lyrics_find", { artist, title, duration }),
  karaokeToggle: () => invoke<void>("karaoke_toggle"),
  favoritesList: () => invoke<Favorite[]>("favorites_list"),
  favoritesPick: () => invoke<number>("favorites_pick"),
  favoritesRemove: (id: string) => invoke<void>("favorites_remove", { id }),
  favoritesMove: (id: string, delta: number) => invoke<void>("favorites_move", { id, delta }),
  favoritesRename: (id: string, name: string) => invoke<void>("favorites_rename", { id, name }),
  favoritesLaunch: (id: string) => invoke<void>("favorites_launch", { id }),
  islandDropToFavorites: (on: boolean) => invoke<void>("island_drop_to_favorites", { on }),
  appInfo: (path: string) => invoke<{ name: string; icon: string | null }>("app_info", { path }),
  startMenu: () => invoke<void>("start_menu"),
  favoritesAddPath: (path: string) => invoke<number>("favorites_add_path", { path }),
  favoritesRemovePath: (exe: string) => invoke<void>("favorites_remove_path", { exe }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  islandSetHitRect: (rect: { x: number; y: number; w: number; h: number }) =>
    invoke<void>("island_set_hit_rect", { label: WINDOW_LABEL, rect }),
};

export function on<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => cb(e.payload));
}

export function onModuleOptions<O>(id: string, cb: (options: O) => void) {
  return on<{ id: string; options: O }>(EVENTS.moduleOptions, (p) => {
    if (p.id === id) cb(p.options);
  });
}
