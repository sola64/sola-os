# liquidglass (fichier fourni)

Bibliothèque **liquidglass** de Youssef Bouane — https://github.com/ybouane/liquidglass
Version : 1.0.3 (fichier `dist/index.js` du paquet npm `@ybouane/liquidglass`, copié tel quel).
Licence : **MIT** (voir le dépôt d'origine).

Pourquoi copiée ici plutôt qu'installée par npm : le paquet lance à l'installation un script
`patch-package` qui n'existe pas dans ses dépendances, ce qui fait échouer `npm install`.
Le fichier publié est autonome (aucune dépendance), on le garde donc tel quel ici.

Pour mettre à jour : `npm pack @ybouane/liquidglass`, extraire, recopier `package/dist/index.js`
et les fichiers `*.d.ts`.
