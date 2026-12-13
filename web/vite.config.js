import vueJsx from "@vitejs/plugin-vue-jsx";
import { defineConfig } from "vite";

// Builds the browser bundle that crates/gsdv-core/build.rs embeds from web/dist.
export default defineConfig({
  plugins: [vueJsx()],
  server: {
    proxy: {
      "/api": { target: "http://127.0.0.1:20050", ws: true },
    },
  },
});
