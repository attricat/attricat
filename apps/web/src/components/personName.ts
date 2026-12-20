import i18n from 'i18next';

/**
 * The address the API gives an account that was deleted at its owner's
 * request: `deleted+<user ID>@attricat.invalid`. It names nobody.
 */
const erasedAccountEmail = /^deleted\+[0-9a-f-]{36}@attricat\.invalid$/;

/** Whether an address is the placeholder of a deleted account. */
export const isErasedAccount = (email: string | null | undefined) =>
  typeof email === 'string' && erasedAccountEmail.test(email);

/**
 * The name to show for a person: their display name, or `fallback` (such as
 * their email) when they have none or it is blank. A deleted account's
 * placeholder address reads as "Deleted user".
 */
export const personName = <T extends string | null | undefined>(
  displayName: string | null | undefined,
  fallback: T,
): string | T =>
  displayName?.trim() ||
  (isErasedAccount(fallback) ? i18n.t('users.deletedUser') : fallback);
