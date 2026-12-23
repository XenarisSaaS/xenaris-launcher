import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react(), tailwindcss()],
  // Tauri attend l'interface toujours à la même adresse : port pris, on le dit au lieu d'en choisir un autre.
  server: { port: 5173, strictPort: true },
  build: {
    // Rien en « data: » dans les scripts et les styles : la CSP du launcher ne l'autorise que pour les images.
    assetsInlineLimit: 0,
  },
});
