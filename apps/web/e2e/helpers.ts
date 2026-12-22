import {
  expect,
  type Browser,
  type Locator,
  type Page,
} from '@playwright/test';
import { parse, stringify } from 'yaml';
import { httpStatus } from '../src/api/httpStatus.ts';
import {
  editorModes,
  editorModeStorageKey,
} from '../src/features/visual-editor/editorModes.ts';
import { e2eApiUrl, e2eMailpitUrl, e2eWebUrl } from './ports.ts';
import { e2eLoginIdentifier } from './workspaceIdentity.ts';

const fixtureEmail = 'fixture@example.test';
const fixturePassword = 'e2e-only-fixture-password';

// Fixture setup uses a second seeded principal so login rotation never revokes
// the browser owner's session saved by global setup.
const signInFixture = async () => {
  const login = await fetch(`${e2eApiUrl}/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      login_identifier: e2eLoginIdentifier,
      email: fixtureEmail,
      password: fixturePassword,
    }),
  });
  if (!login.ok) throw new Error(`E2E fixture login failed: ${login.status}`);
  const cookies = login.headers
    .getSetCookie()
    .map((value) => value.split(';', 1)[0]);
  const csrf = cookies.find((cookie) => cookie.startsWith('attricat_csrf='));
  if (!csrf) throw new Error('E2E fixture login did not issue a CSRF cookie');
  return { cookie: cookies.join('; '), csrf: csrf.split('=', 2)[1] };
};

// One fixture session serves every setup request; it signs in again only
// when a spec revokes it, such as by signing in as the fixture user.
let fixtureSession: ReturnType<typeof signInFixture> | undefined;
const authenticatedHeaders = (renew = false) => {
  if (renew || !fixtureSession) fixtureSession = signInFixture();
  return fixtureSession;
};

export type Blueprint = {
  blueprint: { id: string; code: string; version: number };
};
export type AttricatRecord = { id: string };
export type Context = { id: string; code: string };
export type NewValue = Record<string, unknown>;

export const suffix = () => crypto.randomUUID().slice(0, 8);

export const request = async <T>(
  path: string,
  init?: RequestInit,
): Promise<T> => {
  const send = async (renew: boolean) => {
    const headers = new Headers(init?.headers);
    const auth = await authenticatedHeaders(renew);
    headers.set('Cookie', auth.cookie);
    if (
      !['GET', 'HEAD', 'OPTIONS'].includes(
        (init?.method ?? 'GET').toUpperCase(),
      )
    ) {
      headers.set('X-Attricat-Csrf', auth.csrf);
    }
    return fetch(`${e2eApiUrl}${path}`, { ...init, headers });
  };
  let response = await send(false);
  if (response.status === httpStatus.unauthorized) response = await send(true);
  if (!response.ok) {
    throw new Error(
      `E2E setup request failed: ${response.status} ${await response.text()}`,
    );
  }
  if (response.status === httpStatus.noContent) return undefined as T;
  return response.json() as Promise<T>;
};

export const createBlueprint = (definition: string) =>
  request<Blueprint>('/blueprints', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ definition }),
  });

export const createRecordBlueprint = async (
  code: string,
  name: string,
  attributes: string,
  options: { recordSchema?: string; views?: string } = {},
) => {
  // `attributes` and `views` are YAML documents. `attributes` may declare
  // other top-level keys too; views from both are added to the dropdown one.
  const { views, ...rest } = parse(attributes) as Record<string, unknown>;
  const blueprint = await createBlueprint(
    stringify({
      format_version: 1,
      code,
      name,
      kind: 'record',
      ...(options.recordSchema ? { record_schema: options.recordSchema } : {}),
      ...rest,
      views: {
        dropdown_option: { type: 'dropdown_option', fields: ['title'] },
        ...(views as object | undefined),
        ...(options.views ? parse(options.views).views : {}),
      },
    }),
  );
  return publishRevision(blueprint);
};

export const createRevision = (blueprintId: string, definition: string) =>
  request<Blueprint>(`/blueprints/${blueprintId}/versions`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ definition }),
  });

export const publishRevision = (blueprint: Blueprint) =>
  request<Blueprint>(
    `/blueprints/${blueprint.blueprint.id}/versions/${blueprint.blueprint.version}/publish`,
    { method: 'POST' },
  );

export type Rule = { id: string; code: string; version: number };

/** Creates a disabled data quality rule for a blueprint. */
export const createRule = (blueprint: Blueprint, definition: string) =>
  request<Rule>('/rules', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      blueprint_id: blueprint.blueprint.id,
      definition: `format_version: 1\n${definition}`,
    }),
  });

export const enableRule = (rule: Rule) =>
  request<Rule>(`/rules/${rule.id}/enable`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: '{}',
  });

/** The items of a list the API answers as `{ items: [...] }`. */
export const requestItems = async <T>(
  path: string,
  init?: RequestInit,
): Promise<T[]> => (await request<{ items: T[] }>(path, init)).items;

export const defaultContext = async () => {
  const contexts = await requestItems<Context>('/contexts');
  const context = contexts.find(({ code }) => code === 'default');
  if (!context) throw new Error('E2E setup did not create the default context');
  return context;
};

export const createContext = (code: string, parentId: string, data = {}) =>
  request<Context>('/contexts', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ code, parent_id: parentId, data }),
  });

export const createRecord = async (
  blueprint: Blueprint,
  values: NewValue[] = [],
) => {
  const context = await defaultContext();
  return request<AttricatRecord>('/records', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      blueprint: {
        code: blueprint.blueprint.code,
        version: blueprint.blueprint.version,
      },
      values: values.map((value) => ({ ...value, context_id: context.id })),
    }),
  });
};

export const scalar = (attributeCode: string, value: unknown) => ({
  kind: 'scalar',
  attribute_code: attributeCode,
  value,
});

export const relationship = (
  attributeCode: string,
  targetRecordId: string,
) => ({
  kind: 'relationship',
  attribute_code: attributeCode,
  target_record_id: targetRecordId,
});

export const appendValues = (recordId: string, values: NewValue[]) =>
  request<void>(`/records/${recordId}/values`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ values }),
  });

const onboardingUrlFor = async (email: string) => {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    const { messages } = await fetch(`${e2eMailpitUrl}/api/v1/messages`).then(
      (response) => response.json(),
    );
    const message = messages.find(
      (candidate: { To: Array<{ Address: string }> }) =>
        candidate.To.some((recipient) => recipient.Address === email),
    );
    if (message) {
      const delivered = await fetch(
        `${e2eMailpitUrl}/api/v1/message/${message.ID}`,
      ).then((response) => response.json());
      const rawUrl = JSON.stringify(delivered).match(
        /http:\/\/127\.0\.0\.1:\d+\/onboarding\?[^"\\\s]+/,
      )?.[0];
      if (!rawUrl) throw new Error(`Onboarding email for ${email} had no URL`);
      return new URL(
        rawUrl.replaceAll('\\u0026', '&').replaceAll('&amp;', '&'),
      );
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`Timed out waiting for onboarding email to ${email}`);
};

/** Creates and onboards a workspace member holding one system role. */
export const createMember = async (roleCode: string) => {
  const email = `${roleCode}-${suffix()}@example.test`;
  const password = `${roleCode}-e2e-password`;
  const session = await request<{ workspace_id: string }>('/auth/session');
  const roles = await requestItems<{ id: string; code: string }>(
    '/workspace/assignable-roles',
  );
  const role = roles.find(({ code }) => code === roleCode);
  if (!role) throw new Error(`E2E workspace has no ${roleCode} role`);
  await request('/workspace/users', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      email,
      role_id: role.id,
      scope_type: 'workspace',
      scope_target_id: session.workspace_id,
      expires_at: new Date(Date.now() + 60 * 60 * 1000).toISOString(),
    }),
  });
  const url = await onboardingUrlFor(email);
  const response = await fetch(`${e2eApiUrl}/onboarding/complete`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      invitation_secret: url.searchParams.get('invitation_secret'),
      onboarding_secret: url.searchParams.get('onboarding_secret'),
      password,
    }),
  });
  if (!response.ok) {
    throw new Error(
      `E2E onboarding failed: ${response.status} ${await response.text()}`,
    );
  }
  return { email, password };
};

/** Replaces the whole document in the page's first Monaco editor. */
/**
 * A record field's input by its label. Each field also has a "Details of …"
 * button that a label lookup alone would match.
 */
/** One saved value of a record, as the record form returns it. */
export type FormValue = {
  kind?: string;
  attribute_code: string;
  value?: unknown;
  target_record_id?: string;
};
/** The parts of a record's form the movement tests read. */
export type RecordFormResponse = {
  values: FormValue[];
  applied_movements: string[];
};

export const recordForm = (recordId: string) =>
  request<RecordFormResponse>(`/records/${recordId}`);

/** A record form's saved value of `code`, if it has one. */
export const formValue = (form: RecordFormResponse, code: string) =>
  form.values.find((value) => value.attribute_code === code);

/** The `quantity` field of a record form, named by its code. */
export const quantityField = (page: Page) =>
  page.getByLabel('quantity', { exact: true });

/** The lock a posted movement puts beside its quantity, shown read-only. */
export const postedQuantityLock = (scope: Page | Locator) =>
  scope.locator('[data-field-code="quantity"]').getByRole('img', {
    name: 'Posted, so it can’t change. Correct it with a separate document.',
  });

export const fieldByLabel = (scope: Page | Locator, label: string) =>
  scope.getByLabel(label).and(scope.locator('input, textarea'));

/** The search box of a relationship field. */
export const relationshipBox = (scope: Page | Locator, field: string) =>
  scope.getByRole('combobox', { name: field, exact: true });

/** Picks a record in a relationship field by typing part of its label. */
export const pickRelated = async (
  scope: Page | Locator,
  field: string,
  option: string,
) => {
  const box = relationshipBox(scope, field);
  await box.fill(option);
  await box.page().getByRole('option', { name: option, exact: true }).click();
};

export const replaceDefinition = async (page: Page, value: string) => {
  const editor = page.locator('.monaco-editor').first();
  await expect(editor.locator('.view-lines')).toContainText('code');
  await editor.locator('.view-lines').click();
  // Monaco's EditContext input inserts text at the caret and ignores the
  // selection, so clear the selected document before inserting.
  await page.keyboard.press('Control+End');
  await page.keyboard.press('Shift+Control+Home');
  await page.keyboard.press('Backspace');
  // Pasting keeps the YAML's indentation; typed newlines are auto-indented.
  await page.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await page.evaluate((text) => navigator.clipboard.writeText(text), value);
  await page.keyboard.press('ControlOrMeta+v');
};

/** Signs a new member holding `roleCode` in through the login page. */
export const signInAsMember = async (browser: Browser, roleCode: string) => {
  const member = await createMember(roleCode);
  // Signed out, but driving the blueprint editor's YAML like other specs.
  const context = await browser.newContext({
    storageState: {
      cookies: [],
      origins: [
        {
          localStorage: [
            {
              name: editorModeStorageKey,
              value: JSON.stringify(editorModes.yaml),
            },
          ],
          origin: e2eWebUrl,
        },
      ],
    },
  });
  const page = await context.newPage();
  await page.goto('/login/workspace');
  await page.getByLabel('Workspace', { exact: true }).fill(e2eLoginIdentifier);
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByLabel('Email').fill(member.email);
  await page.getByLabel('Password').fill(member.password);
  await page.getByRole('button', { name: 'Sign in', exact: true }).click();
  await expect(page).toHaveURL(/\/$/);
  return page;
};

/**
 * Resolves with the next rule or workflow run request's response. Navigating
 * before it arrives aborts the request, so no run starts.
 */
export const runNowResponse = (page: Page) =>
  page.waitForResponse(
    (response) =>
      response.request().method() === 'POST' &&
      new URL(response.url()).pathname.endsWith('/run-now'),
  );

/** Resolves with the record page's next inline field save of `recordId`. */
export const recordSave = (page: Page, recordId: string) =>
  page.waitForResponse(
    (response) =>
      response.request().method() === 'PUT' &&
      new URL(response.url()).pathname === `/api/records/${recordId}`,
  );

/**
 * Commits an inline record field by pressing `key` in it (Tab leaves the
 * field, Enter commits a single-line input) and waits for the save to succeed.
 */
export const commitField = async (
  page: Page,
  recordId: string,
  field: Locator,
  key: 'Tab' | 'Enter' = 'Tab',
) => {
  const saved = recordSave(page, recordId);
  await field.press(key);
  expect((await saved).ok()).toBe(true);
};

/**
 * Clears the display preferences the signed-in browser owner stored on the
 * account, so a spec that changes them leaves later specs as they were.
 */
export const clearOwnerPreferences = (page: Page) =>
  page.evaluate(async () => {
    const csrf = document.cookie
      .split('; ')
      .find((cookie) => cookie.startsWith('attricat_csrf='))
      ?.split('=', 2)[1];
    await fetch('/api/auth/preferences', {
      method: 'PATCH',
      headers: {
        'Content-Type': 'application/json',
        'X-Attricat-Csrf': csrf ?? '',
      },
      body: JSON.stringify({
        language: null,
        color_mode: null,
        format_locale: null,
      }),
    });
    localStorage.removeItem('attricat.color-mode');
  });

/** Resolves once the account has stored a preference the page changed. */
export const preferencesSaved = (page: Page) =>
  page.waitForResponse(
    (response) =>
      response.url().endsWith('/api/auth/preferences') && response.ok(),
  );
