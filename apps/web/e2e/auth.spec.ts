import { expect, test } from '@playwright/test';
import { e2eMailpitUrl } from './ports.ts';
import { e2eLoginIdentifier } from './workspaceIdentity.ts';

test('signs in and signs out through browser cookies', async ({ page }) => {
  await page.context().clearCookies();
  await page.goto('/');
  await expect(page).toHaveURL(/\/login$/);
  await page.getByLabel('Workspace', { exact: true }).fill(e2eLoginIdentifier);
  await page.getByRole('button', { name: 'Continue' }).click();
  await expect(page).toHaveURL(
    (url) => url.pathname === `/login/${e2eLoginIdentifier}`,
  );

  await page.getByLabel('Email').fill('fixture@example.test');
  await page.getByLabel('Password').fill('e2e-only-fixture-password');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page).toHaveURL(/\/$/);
  await expect(page.getByRole('button', { name: 'Account' })).toBeVisible();

  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('menuitem', { name: 'Sign out' }).click();
  await expect(page).toHaveURL(/\/login$/);
});

test('returns to an authenticated deep link after sign in', async ({
  page,
}) => {
  await page.context().clearCookies();
  await page.goto('/manage/data-health?staleAfterDays=45#freshness');
  await expect(page).toHaveURL(/\/login$/);

  await page.getByLabel('Workspace', { exact: true }).fill(e2eLoginIdentifier);
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByLabel('Email').fill('fixture@example.test');
  await page.getByLabel('Password').fill('e2e-only-fixture-password');
  await page.getByRole('button', { name: 'Sign in' }).click();

  await expect(page).toHaveURL(
    /\/manage\/data-health\?staleAfterDays=45#freshness$/,
  );
  await expect(
    page.getByRole('heading', { name: 'Data health' }),
  ).toBeVisible();
});

test('signs in again and returns to the page after the session ends', async ({
  page,
}) => {
  const signIn = async () => {
    await page
      .getByLabel('Workspace', { exact: true })
      .fill(e2eLoginIdentifier);
    await page.getByRole('button', { name: 'Continue' }).click();
    await page.getByLabel('Email').fill('fixture@example.test');
    await page.getByLabel('Password').fill('e2e-only-fixture-password');
    await page.getByRole('button', { name: 'Sign in' }).click();
  };
  await page.context().clearCookies();
  // Signing in as soon as the form shows, as a person might.
  await page.goto('/manage/data-health?staleAfterDays=45#freshness');
  await signIn();
  await expect(
    page.getByRole('heading', { name: 'Data health' }),
  ).toBeVisible();

  // The session ends while the page is open; the next request finds out.
  // One 401 is enough: the app does not ask again for every failed query,
  // which a proxy's rate limit on /api/auth/ would refuse.
  let sessionChecks = 0;
  page.on('request', (request) => {
    const { pathname } = new URL(request.url());
    if (pathname === '/api/auth/session' || pathname === '/api/auth/access')
      sessionChecks += 1;
  });
  await page.context().clearCookies();
  // Coming back to the window refetches what is on screen.
  await page.evaluate(() =>
    window.dispatchEvent(new Event('visibilitychange')),
  );
  await expect(page).toHaveURL(/\/login$/);
  expect(sessionChecks).toBeLessThanOrEqual(1);
  await signIn();

  await expect(page).toHaveURL(
    /\/manage\/data-health\?staleAfterDays=45#freshness$/,
  );
});

test('resets a password using a Mailpit-delivered one-time link', async ({
  page,
}) => {
  await page.goto('/password-reset');
  await page.getByLabel('Email').fill('reset@example.test');
  await page.getByRole('button', { name: 'Send reset link' }).click();
  await expect(page.getByText(/If an eligible account/)).toBeVisible();

  // The response does not wait for delivery, so its timing reveals nothing.
  const findMessage = async () => {
    const messages = await fetch(`${e2eMailpitUrl}/api/v1/messages`).then(
      (response) => response.json(),
    );
    return messages.messages.find(
      (candidate: { Subject: string; To: Array<{ Address: string }> }) =>
        candidate.Subject === 'Reset your Attricat password' &&
        candidate.To.some(
          (recipient) => recipient.Address === 'reset@example.test',
        ),
    );
  };
  await expect.poll(findMessage).toBeTruthy();
  const message = await findMessage();
  const delivered = await fetch(
    `${e2eMailpitUrl}/api/v1/message/${message.ID}`,
  ).then((response) => response.json());
  const url = JSON.stringify(delivered).match(
    /http:\/\/127\.0\.0\.1:\d+\/password-reset\/confirm\?token=[A-Za-z0-9_-]+/,
  )?.[0];
  expect(url).toBeTruthy();

  await page.goto(url!);
  await page
    .getByRole('textbox', { name: 'New password', exact: true })
    .fill('new-e2e-reset-password');
  await page.getByLabel('Confirm new password').fill('new-e2e-reset-password');
  await page.getByRole('button', { name: 'Reset your password' }).click();
  await expect(page.getByText(/Your password has been reset/)).toBeVisible();

  await page.goto(url!);
  await page
    .getByRole('textbox', { name: 'New password', exact: true })
    .fill('another-e2e-fixture-password');
  await page
    .getByLabel('Confirm new password')
    .fill('another-e2e-fixture-password');
  await page.getByRole('button', { name: 'Reset your password' }).click();
  await expect(page.getByText(/invalid or expired/)).toBeVisible();

  await page.context().clearCookies();
  await page.goto('/login');
  await page.getByLabel('Workspace', { exact: true }).fill(e2eLoginIdentifier);
  await page.getByRole('button', { name: 'Continue' }).click();
  await page.getByLabel('Email').fill('reset@example.test');
  await page.getByLabel('Password').fill('new-e2e-reset-password');
  await page.getByRole('button', { name: 'Sign in' }).click();
  await expect(page).toHaveURL(/\/$/);
});
