import { expect, test } from '@playwright/test';
import { e2eMailpitUrl } from './ports.ts';
import { createRecordBlueprint, request, suffix } from './helpers.ts';

const futureDateTime = () =>
  new Date(Date.now() + 24 * 60 * 60 * 1000).toISOString().slice(0, 16);

const onboardingUrlFor = async (email: string) => {
  await expect
    .poll(async () => {
      const messages = await fetch(`${e2eMailpitUrl}/api/v1/messages`).then(
        (response) => response.json(),
      );
      return messages.messages.find(
        (candidate: { Subject: string; To: Array<{ Address: string }> }) =>
          candidate.Subject === 'Set up your Attricat workspace account' &&
          candidate.To.some((recipient) => recipient.Address === email),
      )?.ID;
    })
    .toBeTruthy();

  const messages = await fetch(`${e2eMailpitUrl}/api/v1/messages`).then(
    (response) => response.json(),
  );
  const message = messages.messages.find(
    (candidate: { Subject: string; To: Array<{ Address: string }> }) =>
      candidate.Subject === 'Set up your Attricat workspace account' &&
      candidate.To.some((recipient) => recipient.Address === email),
  );
  const delivered = await fetch(
    `${e2eMailpitUrl}/api/v1/message/${message.ID}`,
  ).then((response) => response.json());
  const rawUrl = JSON.stringify(delivered).match(
    /http:\/\/127\.0\.0\.1:\d+\/onboarding\?[^"\\\s]+/,
  )?.[0];
  expect(rawUrl).toBeTruthy();
  return rawUrl!.replaceAll('\\u0026', '&').replaceAll('&amp;', '&');
};

test('manages custom roles through their full lifecycle', async ({ page }) => {
  const roleCode = `attricat_editor_${suffix()}`;
  const renamedCode = `${roleCode}_renamed`;
  const duplicateCode = `${roleCode}_copy`;

  await page.goto('/manage/workspace');
  await expect(page).toHaveURL(/\/manage\/workspace\/?$/);
  await expect(
    page.getByRole('heading', { name: 'Workspace management' }),
  ).toBeVisible();
  await page.getByRole('tab', { name: 'Roles' }).click();

  await page.getByLabel('Role code').fill(roleCode);
  await page.getByLabel(/^blueprints\.read —/).check();
  await page.getByRole('button', { name: 'Create role' }).click();

  let role = page.getByRole('listitem').filter({ hasText: roleCode });
  await expect(role).toContainText('blueprints.read');
  await role.getByRole('button', { name: 'Edit role' }).click();
  const editDialog = page.getByRole('dialog', { name: 'Edit role' });
  await expect(editDialog.getByLabel('Role code')).toBeFocused();
  await editDialog.getByLabel('Role code').fill(renamedCode);
  await editDialog.getByLabel(/^records\.read —/).check();
  await editDialog.getByRole('button', { name: 'Edit role' }).click();

  role = page.getByRole('listitem').filter({ hasText: renamedCode });
  await expect(role).toContainText('records.read');
  await role.getByRole('button', { name: 'Duplicate role' }).click();
  const duplicateDialog = page.getByRole('dialog', { name: 'Duplicate role' });
  await duplicateDialog.getByLabel('New role code').fill(duplicateCode);
  await duplicateDialog.getByRole('button', { name: 'Duplicate role' }).click();

  const duplicate = page
    .getByRole('listitem')
    .filter({ hasText: duplicateCode });
  await expect(duplicate).toContainText('blueprints.read');
  await duplicate.getByRole('button', { name: 'Retire role' }).click();
  const retireDialog = page.getByRole('dialog', { name: 'Retire role' });
  await expect(
    retireDialog.getByRole('combobox', { name: 'Replacement role' }),
  ).toBeFocused();
  await retireDialog.getByRole('button', { name: 'Retire role' }).click();
  await expect(duplicate).toBeHidden();
});

test('grants and revokes a workspace member role', async ({ page }) => {
  const roleCode = `fixture_reader_${suffix()}`;

  await page.goto('/manage/workspace/roles');
  await page.getByLabel('Role code').fill(roleCode);
  await page.getByLabel(/^records\.read —/).check();
  await page.getByRole('button', { name: 'Create role' }).click();
  await expect(
    page.getByRole('listitem').filter({ hasText: roleCode }),
  ).toBeVisible();

  await page.getByRole('tab', { name: 'Members' }).click();
  await expect(page.getByText('fixture@example.test').first()).toBeVisible();
  await page.getByRole('combobox', { name: 'Member' }).click();
  await page.getByRole('option', { name: 'fixture@example.test' }).click();
  await page.getByRole('combobox', { name: 'Role' }).click();
  await page.getByRole('option', { name: roleCode }).click();
  await page.getByRole('button', { name: 'Grant role' }).click();

  const member = page
    .getByRole('listitem')
    .filter({ hasText: 'fixture@example.test' });
  await expect(member).toContainText(roleCode);
  await member.getByRole('button', { name: `Revoke ${roleCode}` }).click();
  await page
    .getByRole('dialog', { name: 'Revoke role?' })
    .getByRole('button', { name: `Revoke ${roleCode}` })
    .click();
  await expect(member).not.toContainText(roleCode);
});

test('creates a workspace user and completes onboarding', async ({
  browser,
  page,
}) => {
  const email = `new-user-${suffix()}@example.test`;
  const password = 'new-user-e2e-password';

  await page.goto('/manage/workspace/invitations');
  const form = page
    .getByRole('heading', { name: 'Create user and invite' })
    .locator('xpath=ancestor::form');
  await form.getByLabel('Email').fill(email);
  await form.getByLabel('Display name (optional)').fill('New teammate');
  await form.getByLabel('Role').click();
  await page.getByRole('option', { name: 'viewer' }).click();
  await form.getByLabel('Expires at').fill(futureDateTime());
  await form.getByRole('button', { name: 'Create user and invite' }).click();

  const invitation = page.getByRole('listitem').filter({ hasText: email });
  await expect(invitation).toContainText('viewer');
  const onboardingUrl = await onboardingUrlFor(email);

  const context = await browser.newContext();
  const onboardingPage = await context.newPage();
  await onboardingPage.goto(onboardingUrl);
  await onboardingPage.getByLabel('Password', { exact: true }).fill(password);
  await onboardingPage.getByLabel('Confirm password').fill(password);
  await onboardingPage
    .getByRole('button', { name: 'Set password and join workspace' })
    .click();
  await expect(onboardingPage).toHaveURL(/\/$/);
  await expect(
    onboardingPage.getByRole('link', { name: 'Browse' }),
  ).toBeVisible();
  await expect(
    onboardingPage.getByRole('link', { name: 'Workspace management' }),
  ).toBeHidden();
  await context.close();
});

test('revokes a pending workspace invitation', async ({ page }) => {
  const email = `revoked-user-${suffix()}@example.test`;

  await page.goto('/manage/workspace/invitations');
  const form = page
    .getByRole('heading', { name: 'Create user and invite' })
    .locator('xpath=ancestor::form');
  await form.getByLabel('Email').fill(email);
  await form.getByLabel('Role').click();
  await page.getByRole('option', { name: 'viewer' }).click();
  await form.getByLabel('Expires at').fill(futureDateTime());
  await form.getByRole('button', { name: 'Create user and invite' }).click();

  const invitation = page.getByRole('listitem').filter({ hasText: email });
  await expect(invitation).toBeVisible();
  await invitation.getByRole('button', { name: 'Revoke' }).click();
  await expect(invitation.getByRole('button', { name: 'Revoke' })).toBeHidden();
});

test('groups shortcuts into collapsible sections by dragging', async ({
  page,
}) => {
  const id = suffix();
  const orders = `Orders ${id}`;
  const invoices = `Invoices ${id}`;
  const section = `Sales ${id}`;
  for (const [code, name] of [
    [`orders_${id}`, orders],
    [`invoices_${id}`, invoices],
  ])
    await createRecordBlueprint(
      code,
      name,
      'attributes:\n  - code: title\n    value_type: string',
    );
  const setNavigation = (entries: object[]) =>
    request('/workspace/navigation', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ explore_navigation: entries }),
    });
  await setNavigation([
    { blueprint_code: `orders_${id}` },
    { blueprint_code: `invoices_${id}` },
  ]);
  try {
    await page.setViewportSize({ width: 1280, height: 900 });
    await page.goto('/manage/workspace/navigation');
    await page.getByRole('button', { name: 'Add section' }).click();
    await page.getByRole('textbox', { name: 'Section name' }).fill(section);

    const handle = await page
      .getByRole('button', { name: `Drag ${invoices}` })
      .boundingBox();
    const dropZone = await page
      .getByText('Drag shortcuts here, or move them here with their arrows.')
      .boundingBox();
    if (!handle || !dropZone) throw new Error('drag targets are not visible');
    const x = handle.x + handle.width / 2;
    await page.mouse.move(x, handle.y + handle.height / 2);
    await page.mouse.down();
    // Move in steps so the pointer sensor activates and sorting follows.
    // The new section sits above the ungrouped shortcuts.
    await page.mouse.move(x, handle.y - handle.height / 2, { steps: 5 });
    await page.mouse.move(x, dropZone.y + dropZone.height / 2, { steps: 20 });
    await page.mouse.up();
    await expect(
      page.getByText(
        'Drag shortcuts here, or move them here with their arrows.',
      ),
    ).toBeHidden();
    await page.getByRole('button', { name: 'Save navigation' }).click();
    await expect
      .poll(() => request('/workspace/navigation'))
      .toEqual({
        explore_navigation: [
          { blueprint_code: `invoices_${id}`, section },
          { blueprint_code: `orders_${id}` },
        ],
        sections: [section],
      });

    await page.goto('/explore');
    const explorer = page.getByRole('navigation', {
      name: /^browse$/i,
    });
    const header = explorer.getByRole('button', { name: section });
    // Sections start collapsed; opening one is remembered.
    await expect(header).toHaveAttribute('aria-expanded', 'false');
    await expect(explorer.getByRole('link', { name: invoices })).toBeHidden();
    await expect(explorer.getByRole('link', { name: orders })).toBeVisible();
    await header.click();
    await expect(header).toHaveAttribute('aria-expanded', 'true');
    await expect(
      explorer.getByRole('group', { name: section }).getByRole('link'),
    ).toContainText([invoices]);
    await page.reload();
    await expect(
      explorer.getByRole('button', { name: section }),
    ).toHaveAttribute('aria-expanded', 'true');

    // The logo opens the dashboard, with each section's shortcuts as cards.
    await page.getByRole('link', { name: 'Attricat dashboard' }).click();
    await expect(page).toHaveURL('/');
    const dashboard = page.getByRole('main');
    await expect(
      dashboard
        .getByRole('region', { name: 'Not in a section' })
        .getByRole('link'),
    ).toContainText([orders]);
    await dashboard
      .getByRole('searchbox', { name: 'Filter shortcuts' })
      .fill(invoices);
    await expect(
      dashboard.getByRole('region', { name: 'Shortcuts' }).getByRole('link'),
    ).toContainText([invoices]);
    await dashboard
      .getByRole('region', { name: section })
      .getByRole('link', { name: invoices })
      .click();
    await expect(page).toHaveURL(
      `/explore?blueprint=invoices_${id}&locked=true`,
    );
  } finally {
    await setNavigation([]);
  }
});
