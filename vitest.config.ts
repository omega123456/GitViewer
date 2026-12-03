import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import { testTimeout } from './src/tests/timeouts';
export default defineConfig({
  plugins: [react()],
  test: {
    environment: 'jsdom',
    include: ['src/tests/**/*.test.{ts,tsx}'],
    setupFiles: ['src/tests/setup.ts'],
    testTimeout: testTimeout,
    coverage: {
      provider: 'v8',
      include: ['src/**/*.{ts,tsx}'],
      thresholds: { lines: 90, functions: 90, statements: 90 },
    },
  },
});
