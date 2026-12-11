import { defineConfig } from "vite";
import { resolve } from "node:path";

// Chaque module = une page HTML = une fenêtre Tauri.
// Pour ajouter un module : créer src/modules/<id>/index.html et l'ajouter ici.
const root = resolve(__dirname, "src");

export default defineConfig({
  root,
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    outDir: resolve(__dirname, "dist"),
    emptyOutDir: true,
    target: "chrome120",
    minify: "esbuild",
    rollupOptions: {
      input: {
        settings: resolve(root, "settings/index.html"),
        island: resolve(root, "modules/island/index.html"),
        karaoke: resolve(root, "karaoke/index.html"),
        hud: resolve(root, "hud/index.html"),
        launchpad: resolve(root, "launchpad/index.html"),
        screensaver: resolve(root, "screensaver/index.html"),
        genie: resolve(root, "genie/index.html"),
        lights: resolve(root, "lights/index.html"),
        snap: resolve(root, "snap/index.html"),
        mission: resolve(root, "mission/index.html"),
        shot: resolve(root, "shot/index.html"),
        shotthumb: resolve(root, "shot/thumb.html"),
        dock: resolve(root, "modules/dock/index.html"),
        launcher: resolve(root, "launcher/index.html"),
        games: resolve(root, "games/index.html"),
        widgets: resolve(root, "modules/widgets/index.html"),
        menubar: resolve(root, "modules/menubar/index.html"),
        switcher: resolve(root, "switcher/index.html"),
        about: resolve(root, "about/index.html"),
        banner: resolve(root, "banner/index.html"),
        quicklook: resolve(root, "quicklook/index.html"),
        lock: resolve(root, "lock/index.html"),
        album: resolve(root, "album/index.html"),
        glow: resolve(root, "glow/index.html"),
        iphone: resolve(root, "iphone/index.html"),
      },
    },
  },
});
