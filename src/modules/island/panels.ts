// Panneaux du lot 2 : météo + agenda (onglet Aujourd'hui), presse-papiers, étagère.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { genericApp, icon } from "../../core/icons";
import { api, EVENTS, on, type CalendarEvent, type Clip, type Favorite, type ShelfItem, type Weather } from "../../core/api";

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const pad2 = (n: number) => String(n).padStart(2, "0");

function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = "", text = ""): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

// ================================================================= météo

/** Icône + description d'un code météo WMO (comme WeatherService.Describe de NotchIsland). */
const WX: { test: (c: number) => boolean; label: string; icon: (day: boolean) => string }[] = [
  { test: (c) => c === 0, label: "Ciel dégagé", icon: (d) => (d ? SUN : MOON) },
  { test: (c) => c === 1 || c === 2, label: "Peu nuageux", icon: (d) => (d ? PARTLY : MOON_CLOUD) },
  { test: (c) => c === 3, label: "Couvert", icon: () => CLOUD },
  { test: (c) => c === 45 || c === 48, label: "Brouillard", icon: () => FOG },
  { test: (c) => c >= 51 && c <= 57, label: "Bruine", icon: () => RAIN },
  { test: (c) => c >= 61 && c <= 67, label: "Pluie", icon: () => RAIN },
  { test: (c) => c >= 71 && c <= 77, label: "Neige", icon: () => SNOW },
  { test: (c) => c >= 80 && c <= 82, label: "Averses", icon: () => RAIN },
  { test: (c) => c === 85 || c === 86, label: "Averses de neige", icon: () => SNOW },
  { test: (c) => c >= 95, label: "Orage", icon: () => STORM },
];
const SUN = "wx-sun";
const MOON = "wx-moon";
const CLOUD = "wx-cloud";
const PARTLY = "wx-partly";
const MOON_CLOUD = "wx-moon-cloud";
const FOG = "wx-fog";
const RAIN = "wx-rain";
const SNOW = "wx-snow";
const STORM = "wx-storm";

export function describe(code: number, isDay: boolean) {
  const w = WX.find((x) => x.test(code)) ?? { label: "Nuageux", icon: () => CLOUD };
  return { label: w.label, svg: icon(w.icon(isDay), "wx-glyph") };
}

function renderWeather(w: Weather | null) {
  const box = $("wx");
  if (!w) {
    box.innerHTML = `<div class="muted">Météo indisponible</div>`;
    return;
  }
  const d = describe(w.code, w.isDay);
  const today = w.days[0];
  box.innerHTML = "";
  const icon = el("span");
  icon.innerHTML = d.svg;
  const text = el("div");
  text.append(el("div", "t", `${Math.round(w.temperature)}°`));
  // Une ligne courte (la place manque) ; le détail au survol.
  const sd = el("div", "d", d.label);
  sd.title = today ? `${w.place} : ${d.label}, ${Math.round(today.min)}° à ${Math.round(today.max)}°` : w.place;
  text.append(sd);
  box.append(icon.firstChild!, text);
}

// ================================================================= agenda

function renderAgenda(events: CalendarEvent[], _configured: boolean) {
  const box = $("agenda");
  box.replaceChildren();
  const now = Date.now();
  const next = events.filter((e) => e.end > now).slice(0, 2);
  if (!next.length) {
    box.append(el("div", "muted", "Aucun événement"));
    return;
  }
  const todayStr = new Date().toDateString();
  const days = ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."];
  for (const e of next) {
    const s = new Date(e.start);
    const sameDay = s.toDateString() === todayStr;
    let when: string;
    if (e.allDay) when = sameDay ? "Auj." : days[s.getDay()];
    else if (e.start <= now) when = "Now";
    else when = `${sameDay ? "" : days[s.getDay()] + " "}${pad2(s.getHours())}:${pad2(s.getMinutes())}`;
    const row = el("div", "ev");
    row.append(el("time", "", when), el("span", "", e.title));
    row.title = e.location ? `${e.title} — ${e.location}` : e.title;
    box.append(row);
  }
}

export async function initToday() {
  let calendarConfigured = false;
  const refreshConfigured = async () => {
    const o = await api.moduleOptions<{ calendarUrl?: string }>("island");
    calendarConfigured = !!o.calendarUrl;
  };
  await refreshConfigured();
  let events: CalendarEvent[] = [];
  await on<Weather | null>(EVENTS.weather, renderWeather);
  await on<CalendarEvent[]>(EVENTS.calendar, async (e) => {
    events = e;
    await refreshConfigured();
    renderAgenda(events, calendarConfigured);
  });
  renderWeather(await api.weatherState());
  events = await api.calendarEvents();
  renderAgenda(events, calendarConfigured);
  // « Now » / heures relatives : petit rafraîchissement chaque minute.
  setInterval(() => renderAgenda(events, calendarConfigured), 60_000);
}

// ================================================================= presse-papiers

const PIN = icon("pin");
const TRASH = icon("trash");

function ago(ms: number) {
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 60) return "à l'instant";
  if (s < 3600) return `il y a ${Math.floor(s / 60)} min`;
  const d = new Date(ms);
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

export async function initClipboard() {
  let items: Clip[] = [];
  let kind = "all";
  let query = "";
  const list = $("clip-list");
  const search = $<HTMLInputElement>("clip-search");

  const iconBtn = (svg: string, title: string, on: boolean, fn: () => void) => {
    const b = el("button", `ib${on ? " on" : ""}`);
    b.innerHTML = svg;
    b.title = title;
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      fn();
    });
    return b;
  };

  const render = () => {
    const q = query.toLowerCase();
    const shown = items.filter(
      (c) =>
        (kind === "all" || c.kind === kind) &&
        (!q || c.text.toLowerCase().includes(q) || (c.ocr ?? "").toLowerCase().includes(q)),
    );
    if (!shown.length) {
      list.innerHTML = `<div class="feed-empty">${
        items.length ? "Aucun résultat" : "Rien de copié pour l'instant"
      }</div>`;
      return;
    }
    list.replaceChildren(
      ...shown.map((c) => {
        const row = el("div", `clip ${c.kind}${c.pinned ? " pinned" : ""}`);
        if (c.kind === "image" && c.thumb) {
          const img = el("img");
          img.src = convertFileSrc(c.thumb);
          img.loading = "lazy";
          const info = el("div", "ci");
          info.append(el("span", "ct", c.ocr ? c.ocr.split("\n")[0] : `Image ${c.width}×${c.height}`));
          info.append(el("small", "", `${ago(c.at)}${c.ocr ? " · texte reconnu" : ""}`));
          row.append(img, info);
        } else {
          row.append(el("span", "ct", c.text.trim()));
        }
        const acts = el("div", "acts");
        if (c.ocr) {
          const t = el("button", "ib txt", "Texte");
          t.title = "Copier le texte reconnu dans l'image";
          t.addEventListener("click", (e) => {
            e.stopPropagation();
            void api.clipboardCopy(c.id, true).then(() => flash(row));
          });
          acts.append(t);
        }
        acts.append(
          iconBtn(PIN, c.pinned ? "Désépingler" : "Épingler (gardé après redémarrage)", c.pinned, () => void api.clipboardPin(c.id, !c.pinned)),
          iconBtn(TRASH, "Supprimer", false, () => void api.clipboardDelete(c.id)),
        );
        row.append(acts);
        row.title = c.kind === "image" ? "Cliquer pour recopier l'image" : "Cliquer pour recopier";
        row.addEventListener("click", (e) => {
          e.stopPropagation();
          void api.clipboardCopy(c.id).then(() => flash(row));
        });
        return row;
      }),
    );
  };

  const flash = (row: HTMLElement) => {
    row.classList.add("copied");
    setTimeout(() => row.classList.remove("copied"), 600);
  };

  document.querySelectorAll<HTMLButtonElement>(".cf").forEach((b) =>
    b.addEventListener("click", (e) => {
      e.stopPropagation();
      kind = b.dataset.kind!;
      document.querySelectorAll(".cf").forEach((x) => x.classList.toggle("active", x === b));
      render();
    }),
  );
  search.addEventListener("click", (e) => e.stopPropagation());
  search.addEventListener("input", () => {
    query = search.value;
    render();
  });
  search.addEventListener("keydown", (e) => {
    if (e.key === "Escape") {
      search.value = "";
      query = "";
      render();
    }
  });

  await on<Clip[]>(EVENTS.clipboard, (c) => {
    items = c;
    render();
  });
  items = await api.clipboardList();
  render();
}

// ================================================================= étagère

const EXT_COLORS: Record<string, string> = {
  pdf: "#ff5d5d", doc: "#4f8cff", docx: "#4f8cff", xls: "#2fbf71", xlsx: "#2fbf71", csv: "#2fbf71",
  ppt: "#ff8a3d", pptx: "#ff8a3d", zip: "#c9a227", rar: "#c9a227", "7z": "#c9a227",
  png: "#b98cff", jpg: "#b98cff", jpeg: "#b98cff", gif: "#b98cff", webp: "#b98cff", svg: "#b98cff",
  mp3: "#ff6ab0", wav: "#ff6ab0", flac: "#ff6ab0", mp4: "#5ad1ff", mkv: "#5ad1ff", mov: "#5ad1ff",
  exe: "#9aa0a6", msi: "#9aa0a6", txt: "#cfcfcf", md: "#cfcfcf",
};

export async function initShelf() {
  let items: ShelfItem[] = [];
  const grid = $("shelf-grid");

  const hint = $("shelf-hint");
  const clear = $("shelf-clear");
  const render = () => {
    // En-tête court : le mode d'emploi complet est dans l'état vide et dans l'infobulle.
    hint.textContent = "Étagère";
    clear.hidden = !items.length;
    if (!items.length) {
      grid.innerHTML = `<div class="feed-empty" style="grid-column:1/-1">Dépose des fichiers ici</div>`;
      return;
    }
    grid.replaceChildren(
      ...items.map((it) => {
        const tile = el("div", "tile");
        const fi = el("div", `fi${it.isDir ? " dir" : ""}${it.source === "download" ? " dl" : ""}`, it.isDir ? "" : it.ext.slice(0, 4));
        if (it.isDir) fi.innerHTML = icon("folder", "dir-ico");
        fi.style.setProperty("--fi", EXT_COLORS[it.ext] ?? "var(--sola-accent)");
        tile.append(fi, el("div", "fn", it.name));
        // Vraie vignette (image, PDF, vidéo… ou l'icône de l'appli associée), comme le Finder.
        if (!it.isDir) {
          void invoke<string | null>("stack_icon", { path: it.path }).then((p) => {
            if (!p || !fi.isConnected) return;
            const img = document.createElement("img");
            img.src = convertFileSrc(p);
            img.alt = "";
            img.draggable = false;
            fi.classList.add("thumb");
            fi.replaceChildren(img);
          });
        }
        tile.title = `${it.name}\n${it.path}`;

        // Glisser vers une autre appli (glisser natif) ; clic = ouvrir ; clic droit = retirer.
        let down: { x: number; y: number } | null = null;
        tile.addEventListener("mousedown", (e) => {
          if (e.button === 0) down = { x: e.clientX, y: e.clientY };
        });
        tile.addEventListener("mousemove", (e) => {
          if (down && Math.hypot(e.clientX - down.x, e.clientY - down.y) > 6) {
            down = null;
            void api.shelfDrag([it.id]);
          }
        });
        tile.addEventListener("mouseup", (e) => {
          if (down && e.button === 0) {
            e.stopPropagation();
            void api.shelfOpen(it.id);
          }
          down = null;
        });
        tile.addEventListener("click", (e) => e.stopPropagation());
        tile.addEventListener("contextmenu", (e) => {
          e.preventDefault();
          e.stopPropagation();
          void api.shelfRemove(it.id);
        });
        return tile;
      }),
    );
  };

  $("shelf-clear").addEventListener("click", (e) => {
    e.stopPropagation();
    void api.shelfClear();
  });
  await on<ShelfItem[]>(EVENTS.shelf, (s) => {
    items = s;
    render();
  });
  items = await api.shelfList();
  render();
}

// ================================================================= favoris

/** onLaunch : appelé après un lancement (l'Island se referme). */
export async function initFavorites(onLaunch: () => void) {
  let items: Favorite[] = [];
  const grid = $("fav-grid");

  const render = () => {
    if (!items.length) {
      grid.innerHTML = `<div class="feed-empty" style="grid-column:1/-1">Aucun favori</div>`;
      return;
    }
    grid.replaceChildren(
      ...items.map((f) => {
        const tile = el("div", "fav");
        if (f.icon) {
          const img = el("img");
          img.src = convertFileSrc(f.icon);
          img.alt = "";
          img.draggable = false;
          tile.append(img);
        } else {
          const g = el("div", "fph gen");
          g.innerHTML = genericApp();
          tile.append(g);
        }
        tile.append(el("span", "", f.name));
        tile.title = `${f.name}\n${f.path}`;
        tile.addEventListener("click", (e) => {
          e.stopPropagation();
          tile.classList.remove("launching");
          void tile.offsetWidth;
          tile.classList.add("launching");
          void api.favoritesLaunch(f.id).then(() => setTimeout(onLaunch, 450));
        });
        return tile;
      }),
    );
  };

  $("fav-add").addEventListener("click", (e) => {
    e.stopPropagation();
    void api.favoritesPick();
  });
  await on<Favorite[]>(EVENTS.favorites, (f) => {
    items = f;
    render();
  });
  items = await api.favoritesList();
  render();
}
