# Barre des tâches de Sola OS

Ce dossier est une version adaptée de **[Lucent Obsidian](https://github.com/Ayoub-Yone/Lucent-Obsidian) 3.0.25**
(commit `20f39f2`), d'Ayoub-Yone et de ses contributeurs, sous [licence MIT](LICENSE).

Changements de Sola OS : lancée et réglée par Sola OS, barre pleine largeur avec les applis au centre, couleurs et
météo reprises de Sola OS, données à part (`%APPDATA%\sola-bar`) ; retirés : assistants IA, comptes, revenus,
réseaux sociaux, installation et mises à jour propres à Lucent.

Ci-dessous, les crédits d'origine.

---

# Credits

## Orchard Core (concepts only)

Lucent's module vocabulary borrows ideas from [Orchard Core](https://github.com/OrchardCMS/OrchardCore),
the open-source .NET CMS by the .NET Foundation and contributors, licensed under the BSD 3-Clause License
([LICENSE.txt](https://github.com/OrchardCMS/OrchardCore/blob/main/LICENSE.txt)).

Ideas taken, re-implemented from scratch:

- **Modules you can switch on and off** (Orchard "features"): Settings › Modules hides a widget module from the
  dock and the picker without losing its place in the layout (`disabledModules`).
- **Recipes**: a JSON file that sets up a site in one step in Orchard; here a `.lucent-recipe.json` holds a dock
  layout and its look.
- **Declared capabilities per module** (Orchard module manifests): each widget lists what it reads or changes on
  the PC (`capabilities`), shown as badges in Settings › Modules.

No Orchard Core source code, assets or text are included in Lucent.

## Libraries

Dependencies keep their own licenses, listed in `Cargo.toml` and the crates' manifests (winit, wgpu, the `windows`
crate, rusqlite, reqwest and the others). `vendor/glyphon` is a patched copy of
[glyphon](https://github.com/grovesNL/glyphon) (MIT, Apache 2.0 or zlib). The Inter typeface is under the SIL Open Font
License (`crates/lucent-render/fonts/Inter-LICENSE.txt`). Glyphs come from [Lucide](https://lucide.dev) (ISC).
Brand logos belong to their owners.
