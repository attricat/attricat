import { expect, test, type Page } from '@playwright/test';

import { checkStartup } from './startupBudget';

const session = {
  user_id: '123e4567-e89b-12d3-a456-426614174000',
  workspace_id: '123e4567-e89b-12d3-a456-426614174001',
  display_name: 'Frontend test',
  email: 'frontend@example.test',
  time_zone: null,
  login_identifier: 'frontend.local',
  workspace_name: 'Frontend test workspace',
  capabilities: {
    audit_read: false,
    blueprints_write: true,
    extensions_manage: false,
    extensions_read: false,
    members_manage: false,
    roles_manage: false,
    tokens_manage: false,
    workspace_navigation_manage: false,
  },
};

/** What every list of an empty workspace answers. */
const emptyList = { items: [], next_cursor: null };

/** Serves an empty signed-in workspace and blocks every external request. */
const mockApi = (page: Page, baseURL: string, externalScripts: string[] = []) =>
  page.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.origin !== new URL(baseURL).origin) {
      if (route.request().resourceType() === 'script')
        externalScripts.push(url.href);
      // Also block optional external resources such as the app's web fonts.
      return route.abort();
    }
    if (url.pathname.startsWith('/api/')) {
      const body = url.pathname === '/api/auth/session' ? session : emptyList;
      return route.fulfill({ json: body });
    }
    return route.continue();
  });

test('keeps Browse startup within budget', async ({ page, baseURL }) => {
  await mockApi(page, baseURL!);
  const timestamp = '2026-01-01T00:00:00Z';
  const blueprint = {
    id: '123e4567-e89b-12d3-a456-426614174002',
    code: 'item',
    name: 'Item',
    kind: 'record',
    version: 1,
    includes: [],
    views: {},
    record_schema: null,
    status: 'published',
    published_at: timestamp,
    created_at: timestamp,
    updated_at: timestamp,
    deleted_at: null,
    definition: '',
    definition_hash: '',
  };
  await page.route(
    /\/api\/blueprints(?:\/catalog|\?include_archived=true)$/,
    (route) => route.fulfill({ json: { items: [blueprint] } }),
  );
  await page.route('**/api/records/search', (route) =>
    route.fulfill({
      json: {
        blueprint: { blueprint, attributes: [] },
        items: [],
        next_cursor: null,
      },
    }),
  );
  await page.goto('/explore');
  await expect(
    page.getByRole('heading', { name: 'Browse', exact: true }),
  ).toBeVisible();
  await expect(page.getByText('No records yet')).toBeVisible();
  await checkStartup(page, { scriptKiB: 2300, scripts: 120, api: 15 });
});

/**
 * The modifier of Monaco's shortcuts. The tests emulate Desktop Chrome, whose
 * Windows user agent makes Monaco bind Ctrl even on a macOS host, where
 * Playwright's `ControlOrMeta` would press ⌘.
 */
const editorModifier = 'Control';

test('loads Monaco and its worker without external network access', async ({
  page,
  baseURL,
}) => {
  const externalScripts: string[] = [];
  const errors: string[] = [];
  const workers: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('worker', (worker) => workers.push(worker.url()));
  await mockApi(page, baseURL!, externalScripts);
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(page.getByRole('dialog')).toHaveCount(0);
  await page.getByRole('button', { name: 'YAML', exact: true }).click();
  const editor = page.locator('.monaco-editor').first();
  await expect(editor).toBeVisible();
  const input = editor.getByRole('textbox', { name: 'Editor content' });
  await checkStartup(page, { scriptKiB: 7000, scripts: 145, api: 10 });
  await input.focus();
  await expect(input).toBeFocused();
  await page.keyboard.press(`${editorModifier}+a`);
  await page.keyboard.insertText(
    'format_version: 1\ncode: offline\nname: Offline\nkind: record\n',
  );
  expect(errors).toEqual([]);
  await expect(editor).toContainText('offline');
  // Editor suggestions exercise the locally configured language features.
  await page.keyboard.press(`${editorModifier}+Space`);
  await expect.poll(() => workers.length).toBeGreaterThan(0);
  expect(
    workers.every((url) => new URL(url).origin === new URL(baseURL!).origin),
  ).toBe(true);
  expect(externalScripts).toEqual([]);
  expect(errors).toEqual([]);
});

test('loads Polish translations only after they are selected', async ({
  page,
}) => {
  const localeRequests: string[] = [];
  page.on('request', (request) => {
    if (/\/assets\/(en|pl)-[^/]+\.js$/.test(new URL(request.url()).pathname))
      localeRequests.push(request.url());
  });
  await page.route('**/api/**', (route) =>
    route.fulfill({
      status: 401,
      json: { error: { code: 'unauthorized', message: 'Sign in' } },
    }),
  );
  await page.goto('/login');
  await expect(
    page.getByRole('button', { name: 'Sign in', exact: true }),
  ).toBeVisible();
  await checkStartup(page, { scriptKiB: 1400, scripts: 20, api: 5 });
  expect(localeRequests.some((url) => /\/en-/.test(url))).toBe(true);
  expect(localeRequests.some((url) => /\/pl-/.test(url))).toBe(false);
  await page.getByRole('combobox', { name: 'Language' }).click();
  await page.getByRole('option', { name: 'Polish' }).click();
  await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
  expect(localeRequests.some((url) => /\/pl-/.test(url))).toBe(true);
});

test('follows the dark theme and edits YAML with language features', async ({
  page,
  baseURL,
}) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await mockApi(page, baseURL!);
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await page.getByRole('button', { name: 'YAML', exact: true }).click();
  const editor = page.locator('.monaco-editor').first();
  await expect(editor).toBeVisible();
  // The dark design token for surfaces.
  await expect(editor.locator('.monaco-editor-background')).toHaveCSS(
    'background-color',
    'rgb(19, 29, 49)',
  );

  const input = editor.getByRole('textbox', { name: 'Editor content' });
  await input.focus();
  await page.keyboard.press(`${editorModifier}+a`);
  await page.keyboard.insertText(
    'format_version: 1\ncode: offline\nnme: Offline\nkind: record  # inline note\ntags: [a]\n',
  );
  // Inline comments are highlighted, and flow sequence items read as values
  // like other plain scalars.
  const tokenClass = (text: RegExp) =>
    editor
      .locator('.view-line span span')
      .filter({ hasText: text })
      .first()
      .getAttribute('class');
  await expect.poll(() => tokenClass(/^#.inline.note$/)).not.toBe('mtk1');
  await expect.poll(() => tokenClass(/^a$/)).toBe(await tokenClass(/^record$/));

  // Ctrl+/ toggles a # line comment.
  await page.keyboard.press(`${editorModifier}+Home`);
  await page.keyboard.press(`${editorModifier}+/`);
  await expect(editor.locator('.view-line').first()).toContainText(
    '# format_version',
  );
  await page.keyboard.press(`${editorModifier}+/`);

  // The misspelled key offers its fix.
  await expect(editor.locator('.squiggly-error').first()).toBeVisible();
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press(`${editorModifier}+.`);
  await expect(page.getByText('Change to “name”')).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(editor).toContainText('name: Offline');
  await expect(editor).not.toContainText('nme');
});

// Pausing before letting go can end the drag over no target.
for (const pause of [0, 100, 600])
  test(`keeps an attribute dropped after ${pause} ms`, async ({
    page,
    baseURL,
  }) => {
    await mockApi(page, baseURL!);
    await page.goto('/manage/blueprints/new');
    await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
    await page.getByRole('button', { name: 'Add attribute' }).click();
    const dialog = page.getByRole('dialog', { name: 'Add attribute' });
    await dialog.getByRole('textbox', { name: 'Label' }).fill('Seat count');
    await dialog.getByRole('combobox', { name: 'Type' }).click();
    await page.getByRole('option', { name: /^Whole number/ }).click();
    await dialog.getByRole('button', { name: 'Add', exact: true }).click();
    const minimum = page.getByRole('textbox', { name: 'Minimum' });
    await minimum.fill('1');
    await minimum.press('Enter');
    const list = page.getByRole('list', { name: 'Attributes' });
    const grip = list.getByRole('button', {
      name: 'Drag to reorder Seat count',
    });
    // Scrolls to it and waits until the closing dialog no longer covers it.
    await grip.hover();
    const handle = await grip.boundingBox();
    const target = await list.getByRole('listitem').first().boundingBox();
    if (!handle || !target) throw new Error('attribute rows are not visible');
    const x = handle.x + handle.width / 2;
    await page.mouse.down();
    await page.mouse.move(x, handle.y - handle.height, { steps: 5 });
    await page.mouse.move(x, target.y + target.height * 0.25, { steps: 20 });
    await page.waitForTimeout(pause);
    await page.mouse.up();
    await expect(page.locator('[data-dnd-dropping]')).toHaveCount(0);
    // The menu follows the definition, not where the rows are drawn.
    await list.getByRole('button', { name: 'Actions for Seat count' }).click();
    await expect(
      page.getByRole('menuitem', { name: 'Move up' }),
    ).toHaveAttribute('aria-disabled', 'true');
  });
