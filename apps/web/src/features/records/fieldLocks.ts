import type { TFunction } from 'i18next';
import { createContext, useContext } from 'react';
import type { StatusTransitionAccess } from './api';
import { attributeLabel } from './recordDisplay';
import { statusCodeLabel, statusOptionLabel, type StatusLock } from './status';

/** Why each locked field cannot be changed, by attribute code. */
export type FieldLocks = ReadonlyMap<string, string>;

const noLocks: FieldLocks = new Map();

/**
 * The record page's field locks. A read-only field shows a lock beside its
 * label with the reason, so the page needs no notice listing the fields.
 */
export const FieldLocksContext = createContext<FieldLocks>(noLocks);

export const useFieldLock = (attributeCode: string) =>
  useContext(FieldLocksContext).get(attributeCode);

/** Statuses the user may move a locked status to by a declared transition. */
export const allowedStatusTargets = (
  lock: StatusLock,
  transitions: readonly StatusTransitionAccess[],
) =>
  transitions
    .filter(
      (edge) =>
        edge.attribute_code === lock.attribute.code &&
        edge.from === lock.option.code &&
        edge.allowed,
    )
    .flatMap((edge) => (edge.to === null ? [] : [edge.to]));

const list = (language: string, items: string[]) =>
  new Intl.ListFormat(language, { type: 'disjunction' }).format(items);

/**
 * How a status lock comes off for this user, or nothing when the page's
 * Unlock action is theirs to use.
 */
const statusUnlockRoute = (
  lock: StatusLock,
  transitions: readonly StatusTransitionAccess[],
  canUnlock: boolean,
  t: TFunction,
  language: string,
) => {
  const targets = allowedStatusTargets(lock, transitions).map(
    (code) => statusCodeLabel(lock.config, code) ?? code,
  );
  if (targets.length > 0)
    return t('records.statusLock.unlockBy', {
      attribute: attributeLabel(lock.attribute),
      targets: list(language, targets),
    });
  if (canUnlock) return undefined;
  const declared = transitions.some(
    (edge) =>
      edge.attribute_code === lock.attribute.code &&
      edge.from === lock.option.code &&
      edge.to !== null,
  );
  return declared
    ? t('records.statusLock.unlockNotPermitted')
    : t('records.statusLock.unlockNone');
};

/**
 * The reason each locked field of a record cannot be changed: its movement
 * was posted, other records link to it, or its status locks it. A field
 * with several locks names each.
 */
export const fieldLockReasons = (
  {
    movementInputs,
    savedCodes,
    referenceLocked,
    statusLocks,
    transitions,
    canUnlock,
  }: {
    /** Attributes the record's posted movement read. */
    movementInputs: ReadonlySet<string>;
    /** Attributes the record has a value for. */
    savedCodes: ReadonlySet<string>;
    /** Attributes locked because other records link to this one. */
    referenceLocked: ReadonlySet<string>;
    statusLocks: readonly StatusLock[];
    transitions: readonly StatusTransitionAccess[];
    /** Whether the user can unlock statuses outside the transitions. */
    canUnlock: boolean;
  },
  t: TFunction,
  language: string,
): FieldLocks => {
  const reasons = new Map<string, string[]>();
  const add = (code: string, reason: string) =>
    reasons.set(code, [...(reasons.get(code) ?? []), reason]);
  // An input the record never set, such as an empty reversal link, has
  // nothing to correct.
  for (const code of movementInputs)
    if (savedCodes.has(code)) add(code, t('records.fieldLock.posted'));
  for (const code of referenceLocked)
    add(code, t('records.fieldLock.referenced'));
  for (const lock of statusLocks) {
    const reason = [
      t('records.fieldLock.status', {
        attribute: attributeLabel(lock.attribute),
        status: statusOptionLabel(lock.option),
      }),
      statusUnlockRoute(lock, transitions, canUnlock, t, language),
    ]
      .filter(Boolean)
      .join(' ');
    for (const code of lock.lockedCodes) add(code, reason);
  }
  return new Map(
    [...reasons].map(([code, items]) => [code, items.join(' ')] as const),
  );
};
