import js from '@eslint/js';
import { defineConfig } from 'eslint/config';
import eslintConfigPrettier from 'eslint-config-prettier/flat';
import globals from 'globals';

export default defineConfig(
  js.configs.recommended,
  {
    files: ['web/**/*.js'],
    languageOptions: {
      // 画面はモジュールではなく普通のscriptタグで読み込んでいる
      sourceType: 'script',
      globals: globals.browser,
    },
  },
  {
    files: ['eslint.config.js'],
    languageOptions: {
      globals: globals.node,
    },
  },
  // Prettierの整形とぶつかるルールを止めるので、最後に置く
  eslintConfigPrettier,
);
