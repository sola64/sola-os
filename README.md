<p align="center"><img src="src-tauri/icons/128x128@2x.png" width="128" alt=""></p>

<h1 align="center">Sola OS</h1>
<p align="center">Ton bureau Windows, en plus beau : Island, barre des menus, barre des tâches, widgets, Launchpad, Mission Control…</p>

<p align="center"><a href="https://github.com/sola64/sola-os/releases/latest"><b>⬇ Télécharger la dernière version</b></a></p>

---

## Ce que ça fait

- **Island** en haut au centre : heure, musique (avec paroles), minuteurs, notifications, presse-papiers, étagère de fichiers, batterie des écouteurs.
- **Barre des menus** : menus de l'appli au premier plan, Centre de contrôle (Wi-Fi, Bluetooth, son, luminosité, mode sombre), Centre de notifications avec météo et agenda.
- **Barre des tâches** qui remplace celle de Windows : applis au centre, musique, météo, icônes cachées, volume et heure, thèmes en verre (d'après [Lucent Obsidian](https://github.com/Ayoub-Yone/Lucent-Obsidian) d'Ayoub-Yone, licence MIT).
- **Launchpad** (toutes les applis) et **Lanceur** (Alt+Espace : applis, fichiers, calculs).
- **Mission Control** (Win+Tab) : toutes les fenêtres côte à côte, en direct.
- **Alt+Tab** à grandes icônes, **captures d'écran** (Alt+Maj+4 / Alt+Maj+3), **rangement des fenêtres** sur le bouton agrandir.
- **Widgets** de bureau, **thèmes** (sombre, clair…), couleur d'accent de Windows, effet Liquid Glass.
- Mises à jour automatiques.

## Installer

Il faut **Windows 10 ou 11 (64 bits)**. Télécharge `Sola.OS_x.y.z_x64-setup.exe` dans la [dernière version](https://github.com/sola64/sola-os/releases/latest) et lance-le.

Windows affiche « Windows a protégé votre ordinateur » parce que l'appli n'est pas signée : clique sur **Informations complémentaires** puis **Exécuter quand même**.

Le mode d'emploi complet est dans [Guide-Sola-OS.md](Guide-Sola-OS.md).

## Développement

Tauri 2 (Rust) + TypeScript + CSS, sans framework.

```powershell
npm install
npm run tauri dev
```

Publier une version : voir `scripts/release.ps1`.

## Crédits

- Icônes : [Phosphor](https://phosphoricons.com) (MIT).
- Effet de verre : [liquidglass](https://github.com/ybouane/liquidglass) (MIT, voir `src/vendor/liquidglass/LICENSE.md`).
