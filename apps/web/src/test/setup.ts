import { cleanup, configure } from '@testing-library/react';
import { afterEach, beforeAll, vi } from 'vitest';
import i18n from 'i18next';

// `findBy` and `waitFor` return as soon as they succeed, so a longer limit than
// the default 1 s costs nothing and keeps tests passing on a busy machine.
configure({ asyncUtilTimeout: 5_000 });

// Monaco's browser/worker runtime is covered by Playwright, not jsdom.
vi.mock('../components/monacoRuntime', () => ({}));

// CodeMirror measures layout, which jsdom lacks; Markdown fields keep the
// textarea they start with, and Playwright covers the source editor.
vi.mock('../features/markdown/markdownSourceEditorLoader', () => ({
  useMarkdownSourceEditor: () => undefined,
}));

// jsdom has no ResizeObserver, which dnd-kit needs at import time. Pointer
// dragging has no layout in jsdom either and is covered by Playwright.
if (!('ResizeObserver' in globalThis)) {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
}

beforeAll(async () => {
  // Only tests that import the app's i18n module initialize translations.
  if (i18n.isInitializing) {
    await new Promise<void>((resolve) => {
      const initialized = () => {
        i18n.off('initialized', initialized);
        resolve();
      };
      i18n.on('initialized', initialized);
    });
  }
});

afterEach(() => {
  cleanup();
  try {
    // Persisted UI state, such as the Inspector's, must not leak between tests.
    localStorage.clear();
  } catch {
    // Some Node versions expose a localStorage that throws without a backing file.
  }
});
