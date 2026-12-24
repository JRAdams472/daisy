import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react()],
  test: {
    environment: 'jsdom',
    globals: true,
    setupFiles: ['./src/test/setup.ts'],
    coverage: {
      provider: 'v8',
      reportsDirectory: './coverage',
      include: ['src/**/*.{ts,tsx}'],
      exclude: [
        'src/types/generated/**',
        'src/kernel-wasm/**',
        'src/test/**',
        'src/main.tsx',
        'src/**/*.test.ts',
        'src/**/*.test.tsx',
      ],
    },
  },
});
