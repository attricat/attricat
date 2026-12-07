import { describe, expect, it } from 'vitest';
import i18n from '../../i18n';
import type { Attribute, StatusTransitionAccess } from './api';
import { fieldLockReasons } from './fieldLocks';
import { savedStatusLocks } from './status';

const saleStatus = (lock: 'all' | string[]): Attribute => ({
  code: 'sale_status',
  name: 'Sale status',
  value_type: 'string',
  value_schema: {
    type: 'string',
    enum: ['reserved', 'sold', 'archived'],
    'x-attricat-status': {
      version: 1,
      options: [
        { code: 'reserved', label: 'Reserved' },
        { code: 'sold', label: 'Sold', lock },
        { code: 'archived', label: 'Archived', lock: 'all' },
      ],
      transitions: [
        { from: 'reserved', to: 'sold', code: 'sell' },
        { from: 'sold', to: 'reserved', code: 'correct-sale' },
        { from: 'sold', to: 'archived', code: 'archive' },
      ],
    },
  },
});
const title: Attribute = { code: 'title', name: 'Title', value_type: 'string' };
const price: Attribute = { code: 'price', name: 'Price', value_type: 'number' };

const edge = (to: string, allowed: boolean): StatusTransitionAccess => ({
  attribute_code: 'sale_status',
  from: 'sold',
  to,
  code: null,
  allowed,
  denial_code: null,
  denial_reason: null,
});

const none: ReadonlySet<string> = new Set();

const reasons = ({
  status = saleStatus('all'),
  value = 'reserved',
  transitions = [],
  canUnlock = false,
  movementInputs = none,
  savedCodes = none,
  referenceLocked = none,
}: {
  status?: Attribute;
  value?: string;
  transitions?: StatusTransitionAccess[];
  canUnlock?: boolean;
  movementInputs?: ReadonlySet<string>;
  savedCodes?: ReadonlySet<string>;
  referenceLocked?: ReadonlySet<string>;
}) =>
  Object.fromEntries(
    fieldLockReasons(
      {
        movementInputs,
        savedCodes,
        referenceLocked,
        statusLocks: savedStatusLocks(
          [status, title, price],
          [
            {
              kind: 'scalar',
              attribute_code: 'sale_status',
              context_id: 'default',
              value,
            },
          ],
          'default',
          [],
        ),
        transitions,
        canUnlock,
      },
      i18n.getFixedT('en'),
      'en',
    ),
  );

describe('fieldLockReasons', () => {
  it('locks only the fields a partial status lock covers, with the way out', () => {
    expect(
      reasons({
        status: saleStatus(['price']),
        value: 'sold',
        transitions: [edge('reserved', true), edge('archived', true)],
      }),
    ).toEqual({
      price:
        'Locked while Sale status is Sold. To unlock, first change Sale status to Reserved or Archived.',
    });
  });

  it('says when no unlocking transition is open to the user', () => {
    expect(
      reasons({ value: 'sold', transitions: [edge('reserved', false)] }).title,
    ).toBe(
      "Locked while Sale status is Sold. You can't make any of the transitions that unlock it.",
    );
    expect(reasons({ value: 'archived' }).price).toBe(
      'Locked while Sale status is Archived. No transition leaves this status, so the lock is permanent.',
    );
  });

  it('leaves the way out to the Unlock action of those who can use it', () => {
    expect(reasons({ value: 'archived', canUnlock: true }).price).toBe(
      'Locked while Sale status is Archived.',
    );
  });

  it('locks a posted movement’s saved inputs and linked fields', () => {
    expect(
      reasons({
        movementInputs: new Set(['title', 'price']),
        // An empty input, such as an unused reversal link, is not named.
        savedCodes: new Set(['price']),
        referenceLocked: new Set(['title']),
      }),
    ).toEqual({
      price: 'Posted, so it can’t change. Correct it with a separate document.',
      title: 'Other records link to this record.',
    });
  });

  it('names every lock on a field', () => {
    expect(
      reasons({
        value: 'archived',
        movementInputs: new Set(['price']),
        savedCodes: new Set(['price']),
      }).price,
    ).toBe(
      'Posted, so it can’t change. Correct it with a separate document. Locked while Sale status is Archived. No transition leaves this status, so the lock is permanent.',
    );
  });

  it('locks nothing on an unlocked record', () => {
    expect(reasons({})).toEqual({});
  });
});
