// Moteur du Launcher : recherche floue, calculatrice (sans eval), conversions, paramètres Windows.

/** minuscules + sans accents, pour comparer « paramètres » et « parametres ». */
export function norm(s: string) {
  return s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

export interface Match {
  score: number;
  marks: number[]; // positions des lettres trouvées (pour les mettre en gras)
}

/**
 * Score flou (plus haut = mieux) : début du nom > début d'un mot > contenu > lettres dans l'ordre.
 * null si ça ne correspond pas.
 */
export function fuzzy(query: string, text: string): Match | null {
  const q = norm(query.trim());
  if (!q) return null;
  const t = norm(text);
  const idx = t.indexOf(q);
  const range = (start: number) => Array.from({ length: q.length }, (_, i) => start + i);
  if (idx === 0) return { score: 1000 - t.length, marks: range(0) };
  if (idx > 0) {
    const wordStart = /[\s\-_.()]/.test(t[idx - 1]);
    return { score: (wordStart ? 800 : 600) - idx - t.length * 0.1, marks: range(idx) };
  }
  // Initiales / lettres dans l'ordre (« vsc » → Visual Studio Code).
  const marks: number[] = [];
  let ti = 0;
  let score = 300;
  let prev = -2;
  for (const ch of q) {
    if (ch === " ") continue;
    const found = t.indexOf(ch, ti);
    if (found < 0) return null;
    if (found === prev + 1) score += 12; // lettres consécutives
    if (found === 0 || /[\s\-_.()]/.test(t[found - 1])) score += 18; // début de mot
    score -= (found - ti) * 1.5; // trous
    marks.push(found);
    prev = found;
    ti = found + 1;
  }
  return score > 120 ? { score, marks } : null;
}

// ---------------------------------------------------------------- calculatrice

const FUNCS: Record<string, (x: number) => number> = {
  sqrt: Math.sqrt, racine: Math.sqrt, sin: Math.sin, cos: Math.cos, tan: Math.tan,
  ln: Math.log, log: Math.log10, abs: Math.abs, round: Math.round, arrondi: Math.round,
};
const CONSTS: Record<string, number> = { pi: Math.PI, e: Math.E };

/** Évalue une expression (+ − × ÷ ^ %, parenthèses, fonctions). null si ce n'est pas un calcul. */
export function calc(input: string): number | null {
  const src = input.replace(/,/g, ".").replace(/×/g, "*").replace(/÷/g, "/").replace(/\s+/g, "").toLowerCase();
  if (!src || !/[\d)]/.test(src) || !/^[\d.+\-*/^%()a-z]+$/.test(src)) return null;
  if (/^\d+(\.\d+)?$/.test(src)) return null; // un nombre seul n'est pas un calcul
  let i = 0;
  const peek = () => src[i];
  const expr = (): number => {
    let v = term();
    while (peek() === "+" || peek() === "-") v = src[i++] === "+" ? v + term() : v - term();
    return v;
  };
  const term = (): number => {
    let v = power();
    while (peek() === "*" || peek() === "/" || peek() === "%") {
      const op = src[i++];
      const r = power();
      v = op === "*" ? v * r : op === "/" ? v / r : v % r;
    }
    return v;
  };
  const power = (): number => {
    const b = unary();
    if (peek() === "^") {
      i++;
      return Math.pow(b, power());
    }
    return b;
  };
  const unary = (): number => (peek() === "-" ? (i++, -unary()) : peek() === "+" ? (i++, unary()) : atom());
  const atom = (): number => {
    if (peek() === "(") {
      i++;
      const v = expr();
      if (src[i++] !== ")") throw 0;
      return v;
    }
    const num = /^\d+(\.\d+)?/.exec(src.slice(i));
    if (num) {
      i += num[0].length;
      return parseFloat(num[0]);
    }
    const word = /^[a-z]+/.exec(src.slice(i));
    if (word) {
      i += word[0].length;
      if (word[0] in CONSTS) return CONSTS[word[0]];
      if (word[0] in FUNCS && peek() === "(") return FUNCS[word[0]](atom());
    }
    throw 0;
  };
  try {
    const v = expr();
    return i === src.length && isFinite(v) ? v : null;
  } catch {
    return null;
  }
}

export function fmtNumber(v: number) {
  if (Math.abs(v) >= 1e15 || (Math.abs(v) < 1e-6 && v !== 0)) return v.toExponential(6);
  return new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 10 }).format(Math.round(v * 1e10) / 1e10);
}

// ---------------------------------------------------------------- conversions

type Unit = { k: number; dim: string };
const U: Record<string, Unit> = {};
const add = (dim: string, k: number, ...names: string[]) => names.forEach((n) => (U[n] = { k, dim }));
add("len", 1, "m", "metre", "metres", "meter", "meters");
add("len", 1000, "km", "kilometre", "kilometres");
add("len", 0.01, "cm");
add("len", 0.001, "mm");
add("len", 1609.344, "mi", "mile", "miles");
add("len", 0.3048, "ft", "pied", "pieds", "feet");
add("len", 0.0254, "in", "pouce", "pouces", "inch", "inches");
add("len", 0.9144, "yd", "yard", "yards");
add("mass", 1, "kg", "kilo", "kilos");
add("mass", 0.001, "g", "gramme", "grammes");
add("mass", 0.45359237, "lb", "lbs", "livre", "livres");
add("mass", 0.028349523, "oz", "once", "onces");
add("mass", 1000, "t", "tonne", "tonnes");
add("vol", 1, "l", "litre", "litres");
add("vol", 0.001, "ml");
add("vol", 0.01, "cl");
add("vol", 3.785411784, "gal", "gallon", "gallons");
add("data", 1, "o", "octet", "octets", "b", "byte", "bytes");
add("data", 1024, "ko", "kb", "kio");
add("data", 1024 ** 2, "mo", "mb", "mio");
add("data", 1024 ** 3, "go", "gb", "gio");
add("data", 1024 ** 4, "to", "tb", "tio");
add("time", 1, "s", "sec", "seconde", "secondes");
add("time", 60, "min", "minute", "minutes");
add("time", 3600, "h", "heure", "heures");
add("time", 86400, "j", "jour", "jours", "d", "day", "days");
add("time", 604800, "sem", "semaine", "semaines");
add("speed", 1, "km/h", "kmh");
add("speed", 1.609344, "mph");
add("speed", 3.6, "m/s");

const TEMP = ["c", "°c", "celsius", "f", "°f", "fahrenheit", "k", "kelvin"];

/** « 10 km en miles », « 72 f to c », « 5 go en mo ». */
export function convert(input: string): { value: number; label: string } | null {
  const m = /^\s*(-?[\d.,]+)\s*([a-z°/]+)\s+(?:en|to|in|vers|->|=)\s+([a-z°/]+)\s*$/i.exec(norm(input));
  if (!m) return null;
  const v = parseFloat(m[1].replace(",", "."));
  const [from, to] = [m[2], m[3]];
  if (isNaN(v)) return null;
  if (TEMP.includes(from) && TEMP.includes(to)) {
    const c = from.includes("f") ? (v - 32) * 5 / 9 : from.startsWith("k") ? v - 273.15 : v;
    const r = to.includes("f") ? c * 9 / 5 + 32 : to.startsWith("k") ? c + 273.15 : c;
    const sym = to.includes("f") ? "°F" : to.startsWith("k") ? "K" : "°C";
    return { value: r, label: sym };
  }
  const a = U[from];
  const b = U[to];
  if (!a || !b || a.dim !== b.dim) return null;
  return { value: (v * a.k) / b.k, label: to };
}

// ---------------------------------------------------------------- paramètres Windows

export const SETTINGS: [string, string, string][] = [
  ["Wi-Fi", "ms-settings:network-wifi", "réseau internet sans fil"],
  ["Bluetooth et appareils", "ms-settings:bluetooth", "casque souris manette"],
  ["Affichage", "ms-settings:display", "écran résolution luminosité hdr"],
  ["Son", "ms-settings:sound", "audio volume micro haut-parleurs"],
  ["Notifications", "ms-settings:notifications", ""],
  ["Alimentation et batterie", "ms-settings:powersleep", "veille énergie"],
  ["Stockage", "ms-settings:storagesense", "disque espace"],
  ["Applications installées", "ms-settings:appsfeatures", "désinstaller programmes"],
  ["Applications par défaut", "ms-settings:defaultapps", "navigateur par défaut"],
  ["Applications au démarrage", "ms-settings:startupapps", "démarrage automatique"],
  ["Arrière-plan", "ms-settings:personalization-background", "fond d'écran wallpaper"],
  ["Couleurs", "ms-settings:colors", "mode sombre accent"],
  ["Thèmes", "ms-settings:themes", "personnalisation"],
  ["Barre des tâches", "ms-settings:taskbar", ""],
  ["Souris", "ms-settings:mousetouchpad", "pavé tactile curseur"],
  ["Clavier et saisie", "ms-settings:typing", ""],
  ["Date et heure", "ms-settings:dateandtime", "horloge fuseau"],
  ["Langue et région", "ms-settings:regionlanguage", ""],
  ["Confidentialité et sécurité", "ms-settings:privacy", "caméra micro autorisations"],
  ["Windows Update", "ms-settings:windowsupdate", "mises à jour"],
  ["Sécurité Windows", "windowsdefender:", "antivirus pare-feu"],
  ["Informations système", "ms-settings:about", "à propos pc version"],
  ["Imprimantes et scanners", "ms-settings:printers", ""],
  ["VPN", "ms-settings:network-vpn", ""],
  ["Mode avion", "ms-settings:network-airplanemode", ""],
  ["Comptes", "ms-settings:yourinfo", "utilisateur"],
  ["Accessibilité", "ms-settings:easeofaccess", ""],
  ["Jeux", "ms-settings:gaming-gamebar", "game bar"],
  ["Projeter", "ms-settings:project", "second écran"],
  ["Gestionnaire des tâches", "taskmgr", "processus"],
  ["Panneau de configuration", "control", ""],
];
