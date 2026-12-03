// Accueil au premier lancement : 3 étapes (apparence, modules, c'est prêt). Affiché une seule fois.
import { api, type Snapshot } from "../core/api";
import { icon } from "../core/icons";

const KEY = "sola-welcome-v1";

/** Modules proposés à l'accueil (les autres restent réglables ensuite). */
const PICK = ["island", "menubar", "dock", "widgets", "launcher", "switcher"];

export function welcomeDone() {
  return localStorage.getItem(KEY) === "1";
}

export function showWelcome(snap: Snapshot, onDone: () => void) {
  const box = document.createElement("div");
  box.className = "welcome";
  document.body.append(box);
  let step = 0;
  let theme = snap.theme === "clair" ? "clair" : "sola-nuit";
  const enabled = new Map(snap.modules.filter((m) => PICK.includes(m.id)).map((m) => [m.id, m.enabled]));

  const finish = async () => {
    localStorage.setItem(KEY, "1");
    box.classList.add("out");
    setTimeout(() => box.remove(), 260);
    onDone();
  };

  const render = () => {
    const dots = `<div class="w-dots">${[0, 1, 2].map((i) => `<i class="${i === step ? "on" : ""}"></i>`).join("")}</div>`;
    let body = "";
    if (step === 0) {
      body = `
        <div class="w-logo">${icon("sola")}</div>
        <h1>Bienvenue dans Sola OS</h1>
        <p>Choisis l'apparence. Tu pourras la changer à tout moment.</p>
        <div class="w-themes">
          <button data-theme="sola-nuit" class="${theme === "sola-nuit" ? "on" : ""}"><span class="sw dark"></span>Sombre</button>
          <button data-theme="clair" class="${theme === "clair" ? "on" : ""}"><span class="sw light"></span>Clair</button>
        </div>`;
    } else if (step === 1) {
      body = `
        <h1>Que veux-tu utiliser ?</h1>
        <p>Chaque élément s'active ou se désactive à tout moment dans les Réglages.</p>
        <div class="w-mods">${snap.modules
          .filter((m) => PICK.includes(m.id))
          .map((m) => `<label><input type="checkbox" data-mod="${m.id}" ${enabled.get(m.id) ? "checked" : ""}><span><b></b><small></small></span></label>`)
          .join("")}</div>`;
    } else {
      body = `
        <div class="w-logo">${icon("check")}</div>
        <h1>C'est prêt</h1>
        <div class="w-tips">
          <div><kbd>Alt</kbd> + <kbd>Espace</kbd><span>chercher une appli, un fichier, un calcul</span></div>
          <div><kbd>Alt</kbd> + <kbd>Tab</kbd><span>passer d'une appli à l'autre</span></div>
          <div><kbd>Win</kbd> + <kbd>Tab</kbd><span>voir toutes les fenêtres</span></div>
          <div><b>Survoler l'Island</b><span>heure, musique, minuteurs, étagère</span></div>
          <div><b>Clic sur l'heure</b><span>notifications</span></div>
          <div><kbd>Alt</kbd> + <kbd>Maj</kbd> + <kbd>4</kbd><span>capture d'une zone de l'écran</span></div>
        </div>
        <p class="w-note">Windows peut te demander l'accès aux notifications : accepte pour les voir dans l'Island.</p>`;
    }
    box.innerHTML = `<div class="w-card">${body}<div class="w-foot">${dots}<div class="w-btns">
      ${step > 0 ? '<button class="btn ghost" data-act="back">Retour</button>' : '<button class="btn ghost" data-act="skip">Passer</button>'}
      <button class="btn primary" data-act="next">${step === 2 ? "Commencer" : "Continuer"}</button></div></div></div>`;

    // Noms et descriptions des modules : posés en texte (jamais en HTML).
    box.querySelectorAll<HTMLInputElement>("[data-mod]").forEach((cb) => {
      const m = snap.modules.find((x) => x.id === cb.dataset.mod)!;
      const span = cb.nextElementSibling!;
      span.querySelector("b")!.textContent = m.name;
      span.querySelector("small")!.textContent = m.description;
      cb.addEventListener("change", () => enabled.set(m.id, cb.checked));
    });
    box.querySelectorAll<HTMLButtonElement>("[data-theme]").forEach((b) =>
      b.addEventListener("click", () => {
        theme = b.dataset.theme!;
        void api.setTheme(theme);
        render();
      }),
    );
    box.querySelector<HTMLButtonElement>('[data-act="next"]')!.addEventListener("click", async () => {
      if (step === 1) {
        for (const [id, on] of enabled) {
          const was = snap.modules.find((m) => m.id === id)?.enabled;
          if (was !== on) await api.setModuleEnabled(id, on).catch(() => {});
        }
      }
      if (step === 2) return void finish();
      step++;
      render();
    });
    box.querySelector('[data-act="back"]')?.addEventListener("click", () => {
      step--;
      render();
    });
    box.querySelector('[data-act="skip"]')?.addEventListener("click", () => void finish());
  };
  render();
}
