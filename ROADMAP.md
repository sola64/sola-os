# Sola OS — Roadmap

Surcouche de bureau pour Windows 11 en Tauri 2 (Rust + TypeScript + CSS).
Principes de chaque phase : **fin, fluide (60 fps, ressorts), personnalisable, léger en RAM**.

---

## ✅ Phase 1 — Le socle *(en cours de test)*

- Architecture modulaire : un module = une fenêtre transparente sans bordure, activable à chaud
  (`src-tauri/src/modules/`, `src/modules/`).
- Thèmes JSON (couleurs, matériau Mica/Acrylic, arrondis, vitesse et ressort des animations, police),
  changement à chaud + édition à chaud du fichier du thème actif.
- Réglages stylés (modules, apparence, Island, général).
- Icône dans la zone de notification (clic gauche : réglages ; clic droit : modules, thème, quitter).
- Lancement au démarrage (`--autostart` = démarrage discret).
- Module **Island** : pilule en haut de l'écran, heure, ressort à l'apparition, agrandissement au survol
  (date, semaine, progression du jour), clic = épingler, clic droit = réglages.

**Dettes connues à traiter avant la phase 2**
- Island sur l'écran principal uniquement. ~~Masquage en plein écran~~ → fait (Migration, item 1).
- Repositionnement automatique au changement de résolution / DPI.
- Cliquer l'Island lui donne le focus (passer en `WS_EX_NOACTIVATE`).

---

## 🔄 Migration NotchIsland

But : retrouver dans l'Island de Sola OS tout ce que fait NotchIsland (WPF, `..\NotchIsland`), puis l'arrêter.
On ne modifie jamais le code de NotchIsland ; on s'en inspire.

**Étape A (fait, validé)** : module « NotchIsland » dans Sola OS.
Activé, il lance l'exe et masque l'Island de Sola ; désactivé, il quitte NotchIsland proprement
(événement `NotchIsland.Quit`, arrêt forcé seulement au bout de 5 s) et réaffiche l'Island.
Il donne aussi accès aux réglages de NotchIsland et permet de couper son démarrage autonome
(clé `HKCU\…\Run\NotchIsland`), uniquement sur clic de l'utilisateur.

**Une seule Island (fait, validé)** : le module NotchIsland n'apparaît plus à part. Réglages › Island ›
**Moteur** : « Sola » ou « NotchIsland » (l'app WPF, pilotée par Sola OS). L'ancienne config est migrée.

**Étape B : portage, par ordre de priorité, par lots.** Chaque lot = une étape testée par l'utilisateur.
- ✅ **Lot 1** *(musique validée ; volume, minuteur, rappels à confirmer)* : items 2 à 4 (musique, volume, minuteurs et rappels).
  Services Rust dans `src-tauri/src/services/` (music.rs = SMTC, volume.rs = Core Audio, timers.rs = minuteur +
  rappels sauvegardés dans timers.json). Island : onglets Musique et Minuteur, pochette + égaliseur dans la pilule,
  molette = volume. Réglages › Island : choix du lecteur, rappels (heure, libellé, jours).
  Pas encore porté : visualiseur audio réel, karaoké / paroles (lot 3), choix du lecteur depuis l'Island.
- 🧪 **Lot 2** *(codé, retours partiels)* : items 5 à 8 (météo et agenda, presse-papiers, étagère et OCR, téléchargements).
  Services : weather.rs (Open-Meteo), calendar.rs (iCal + RRULE + fuseaux IANA, alerte 5 min avant), clipboard.rs
  (historique texte/liens/images, respect des contenus confidentiels, OCR Windows), shelf.rs (étagère + dossier
  Téléchargements), winrt.rs (HTTP et OCR de Windows, sans dépendance réseau). Island : onglet Aujourd'hui enrichi,
  onglets Presse-papiers et Étagère, dépôt de fichiers sur l'Island, glisser natif vers les applis.
- ✅ **Lot 3** *(karaoké et égaliseur validés)* : items 9 à 11 (caméra et micro, batteries, visualiseur et paroles).
  Services : devices.rs (registre CapabilityAccessManager, batteries Bluetooth + GATT, DualSense en HID),
  audio.rs (capture loopback + FFT 2048 points, 24 bandes, gain automatique ; actif seulement pendant la lecture),
  lyrics.rs (LRCLIB). Island : points vert / orange caméra et micro, onglet Appareils, vrai égaliseur dans la
  pilule et l'onglet Musique, ligne de paroles synchronisée, fenêtre Karaoké plein écran (src/karaoke/).
- 🧪 **Lot 4** *(codé, à tester)* : item 14, favoris. Service favorites.rs (icônes 96 px extraites comme l'Explorateur,
  lancement ShellExecute, sélecteur de fichiers Windows). Island : onglet ★ Favoris, rebond au lancement, dépôt d'un
  .exe / raccourci sur l'Island. Réglages : ajouter, renommer, réordonner, retirer.
  ❌ Items 12 (assistant Gemini) et 13 (mini-navigateur) : **abandonnés, choix de l'utilisateur** (2026-12-02).
- 🧪 **Lot 5** *(Dock en cours — voir Phase 2 ; Liquid Glass fait)* : items 15 et 16 (barre des tâches et Dock = Phase 2, effet verre, multi-écrans).
Source NotchIsland entre parenthèses.

1. ✅ **Socle « activités » de l'Island** : file de priorités (alerte > volume > notification > minuteur >
   musique > horloge), onglets dans la vue agrandie, masquage auto en plein écran (`_hiddenForFullscreen`).
   *Prérequis de tout le reste ; règle aussi la dette « plein écran » de la Phase 1.* (MainWindow.xaml.cs)
   → API Rust `island::push_activity` / `end_activity` pour les services à venir ; onglets « Aujourd'hui » et
   « Activité » (historique) ; boutons de test dans Réglages › Island.
2. **Musique** : titre, artiste, pochette, contrôles, progression cliquable, couleur tirée de la pochette,
   choix du lecteur (SMTC Windows, crate `windows`). (MediaService, MainWindow.Music, MainWindow.Accent)
3. **Volume** : affichage dans l'Island quand il change, molette pour le régler. (VolumeService, MainWindow.Volume)
4. **Minuteurs et rappels** : minuteur, rappels à heure fixe, alerte animée. (Reminder, MainWindow.Reminders)
5. **Aujourd'hui : météo et agenda** : Open-Meteo (sans clé), agenda iCal (.ics), alerte 5 min avant
   un événement. (WeatherService, CalendarService, MainWindow.Today)
6. **Presse-papiers** : historique texte et images, recopie en un clic. (MainWindow.xaml.cs, presse-papiers)
7. **Étagère et captures avec OCR** : glisser-déposer de fichiers dans l'Island, captures, texte extrait
   par l'OCR hors ligne de Windows. (Shelf, OcrService)
8. **Téléchargements vers l'étagère** : fichier terminé, ajouté automatiquement. (DownloadWatcher)
9. **Indicateurs caméra et micro** : quelle app les utilise. (PrivacyMonitor)
10. **Batteries** : appareils Bluetooth et manette DualSense (USB / Bluetooth). (BluetoothBattery, DualSenseBattery)
11. **Visualiseur audio et paroles** : spectre réel (loopback), paroles synchronisées LRCLIB, karaoké
    plein écran. (AudioVisualizer, LyricsService, KaraokeWindow)
12. ❌ *(abandonné)* **Assistant IA Gemini** : conversation dans l'Island avec presse-papiers, captures, musique et rappels.
    La clé API est saisie par l'utilisateur dans les réglages et stockée localement ; jamais dans le chat.
    (GeminiService, MainWindow.Assistant)
13. ❌ *(abandonné)* **Mini-navigateur** sous l'Island : sites épinglés, chat Twitch. (WebDrawer)
14. **Lanceur de favoris** (onglet de l'Island) : sera fusionné avec la Phase 3. (MainWindow.Launcher)
15. **Barre des tâches et Dock** : barre fine, Dock magnétique, aperçus de fenêtres, épinglage.
    Fusionné avec la **Phase 2** ci-dessous. (TaskbarWindow.*, WindowList, WindowPreview)
16. 🧪 *(verre codé, à tester ; multi-écrans à faire)* **Effet verre** — bibliothèque [liquidglass](https://github.com/ybouane/liquidglass) (MIT, copiée dans `src/vendor/liquidglass`) + capture Rust de l'arrière-plan (`modules/glass.rs`) (flou de ce qu'il y a derrière l'Island) et **une Island par écran**.
    (BackdropCapture, multi-écrans)

Quand tout est porté : désactiver le module NotchIsland, réactiver l'Island de Sola, désinstaller NotchIsland.

---

## ✅ Phase 2 — Barre des tâches

Le Dock a été remplacé (décembre 2026) par une barre des tâches complète : dossier `bar/`, programme `sola-bar.exe` lancé par
`src-tauri/src/modules/bar.rs`, d'après Lucent Obsidian (MIT). Compiler : `scripts/build-bar.ps1`. Ce qui suit décrit l'ancien Dock.

### Ancien Dock *(retiré)*

Fait : modules/dock.rs + src/modules/dock/ ; services/windows.rs (fenêtres ouvertes, activer / réduire / fermer,
nom et icône des applis). Grossissement magnétique (cloche, un ressort par icône), applis épinglées = Favoris,
applis ouvertes après un séparateur, point sous les applis ouvertes, rebond jusqu'à l'ouverture de la fenêtre,
bulle de nom, menu clic droit façon Mac (fenêtres, Garder dans le Dock, Afficher dans l'Explorateur, Fermer),
bouton Démarrer, masquage auto, réservation de la place (AppBar), masquage de la barre Windows (restaurée à la
fermeture et après un plantage), Liquid Glass (core/glass.ts, partagé avec l'Island).

Reste :

- Fenêtre en bas d'écran, réservation d'espace (AppBar `SHAppBarMessage`, cf. NotchIsland) ou mode flottant.
- Apps épinglées + fenêtres ouvertes (énumération `EnumWindows`, icônes extraites en Rust, cache disque).
- Agrandissement « magnétique » au survol (ressorts par icône), indicateurs d'apps ouvertes, rebond au lancement.
- Option de masquage de la barre des tâches Windows (restaurée à la fermeture, même en cas de crash).
- Glisser-déposer pour réorganiser ; menus contextuels ; corbeille.
- Réglages : taille, grossissement, position (bas / gauche / droite), masquage auto.

## Phase 3 — Launcher ✅ (Alt+Espace : applis, fichiers, paramètres, calculs, conversions, commandes, web)

- Raccourci global (ex. `Alt+Espace`), fenêtre centrale avec flou, ouverture en ressort.
- Recherche floue : apps (menu Démarrer, UWP), fichiers récents, paramètres Windows.
- Calculatrice, conversions d'unités, commandes (`>`), recherche web optionnelle.
- Index en Rust (incrémental), résultats < 16 ms, navigation 100 % clavier.
- Extensions simples déclarées en JSON.

## Phase 4 — Widgets ✅ (horloge, météo, calendrier, système, notes, musique, batteries ; mode édition S/M/L)

- Widgets posés sur le bureau (fenêtres « desktop-level », derrière les apps).
- Premiers widgets : horloge analogique, calendrier, météo (sans clé API, ex. Open-Meteo), moniteur système
  (CPU / RAM / réseau), notes rapides, lecteur multimédia (SMTC Windows).
- Mode édition : grille magnétique, redimensionnement, tailles S / M / L.
- L'Island récupère le lecteur multimédia et les notifications (activités en direct).

## Phase 5 — Store de thèmes (en partie ✅ : éditeur avec aperçu en direct, import/export JSON, galerie de 8 thèmes intégrée ; reste : dépôt en ligne, fond d'écran et icônes dans le thème, thèmes jour/nuit)

- Galerie intégrée aux réglages : aperçu en direct avant application.
- Éditeur visuel de thème (pipette, ressorts réglables avec prévisualisation, polices).
- Import / export `.solatheme` (JSON + fond d'écran + icônes), installation par glisser-déposer.
- Dépôt communautaire (index JSON statique hébergé), mises à jour des thèmes, notation.
- Thèmes dynamiques : jour / nuit, couleur extraite du fond d'écran.

## Phase 6 — Écran de verrouillage 🧪 (codé : rideau Sola qui passe la main au verrouillage de Windows ; à tester)

- Écran plein écran Sola (horloge géante, widgets, médias) affiché à `Win+L` / après inactivité,
  *au-dessus* du verrouillage Windows natif (qui reste la vraie sécurité — Sola ne gère jamais de mot de passe).
- Animation de déverrouillage (glissement vers le haut) qui révèle l'écran Windows Hello.
- Fond animé / diaporama, notifications masquées par défaut (confidentialité).

---

## Plus tard

- Multi-écrans complet (un Island / Dock par écran).
- Centre de contrôle (volume, luminosité, Wi-Fi, Bluetooth, mode concentration).
- Mises à jour automatiques signées (plugin updater Tauri).
- Installeur NSIS final.

## Lot « Mac » (décembre 2026)

- ✅ Barre des menus en haut (appli active + actions, musique, batterie, réseau, son, date/heure), place réservée, une par écran.
- ✅ Centre de contrôle : Wi-Fi, Bluetooth, Ne pas déranger, mode sombre, luminosité (DDC/CI ou WMI), son, lecture en cours.
- ✅ Coins actifs (4 coins, 9 actions, muets en plein écran et pendant un glisser-déposer).
- ✅ Notifications Windows dans l'Island (UserNotificationListener, lecture locale).
- ✅ Piles dans le Dock (Téléchargements, Documents, Bureau, Images) avec vignettes.
- ✅ Allègement : capture adaptative du verre, verre du Launcher libéré après 1 min caché.
- À proposer : limiter les processus WebView2 (--renderer-process-limit), boucle d'animation de liquidglass au repos, hauteur dynamique de la fenêtre de la barre des menus.
