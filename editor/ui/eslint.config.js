import js from '@eslint/js';
import svelte from 'eslint-plugin-svelte';
import tseslint from 'typescript-eslint';

export default tseslint.config(
  { ignores: ['dist/**', 'node_modules/**', 'coverage/**'] },
  {
    languageOptions: {
      globals: {
        browser: 'readonly',
        document: 'readonly',
        fetch: 'readonly',
        HTMLElement: 'readonly',
        HTMLIFrameElement: 'readonly',
        KeyboardEvent: 'readonly',
        localStorage: 'readonly',
        location: 'readonly',
        MessageEvent: 'readonly',
        performance: 'readonly',
        sessionStorage: 'readonly',
        URL: 'readonly',
        WebSocket: 'readonly',
        window: 'readonly',
        setTimeout: 'readonly'
      }
    }
  },
  js.configs.recommended,
  ...tseslint.configs.recommended,
  ...svelte.configs.recommended,
  {
    files: ['**/*.svelte'],
    languageOptions: { parserOptions: { parser: tseslint.parser } },
    rules: {
      'svelte/require-each-key': 'off',
      'svelte/no-useless-mustaches': 'off'
    }
  },
  {
    files: ['e2e/**/*.mjs', 'wdio.*.mjs'],
    languageOptions: {
      globals: {
        browser: 'readonly',
        describe: 'readonly',
        it: 'readonly',
        before: 'readonly',
        after: 'readonly',
        $: 'readonly',
        process: 'readonly'
      }
    }
  }
);
