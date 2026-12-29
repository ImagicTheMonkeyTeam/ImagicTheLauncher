import tailwindcss from '@tailwindcss/vite';
import { defineConfig } from 'vite';
import solid from 'vite-plugin-solid';

export default defineConfig({
    plugins: [solid(), tailwindcss()],
    clearScreen: false,
    resolve: { alias: { '@': '/src' } },
    server: { port: 5180, strictPort: true, fs: { allow: ['.'] }, watch: { ignored: ['**/src-tauri/**'] } },
    build: { outDir: 'dist', emptyOutDir: true, target: 'es2022' }
});
