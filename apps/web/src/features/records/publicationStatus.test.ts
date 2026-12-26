import { describe, expect, it } from 'vitest';
import type { RecordPublicationStatus } from './api';
import { approvalLapsed, canUnpublish } from './publicationStatus';

const publication = (
  overrides: Partial<RecordPublicationStatus>,
): RecordPublicationStatus => ({
  context_id: '123e4567-e89b-12d3-a456-426614174000',
  context_code: 'storefront',
  status: 'not_published',
  published_at: null,
  published_by_user_id: null,
  ...overrides,
});

describe('publication status', () => {
  it.each(['record_changed', 'context_changed'] as const)(
    'can unpublish after %s ended the approval',
    (withdrawn_reason) => {
      expect(approvalLapsed(publication({ withdrawn_reason }))).toBe(true);
      expect(canUnpublish(publication({ withdrawn_reason }))).toBe(true);
    },
  );

  it.each(['manual', 'checks_failed', null, undefined] as const)(
    'has nothing to unpublish after %s',
    (withdrawn_reason) => {
      expect(canUnpublish(publication({ withdrawn_reason }))).toBe(false);
    },
  );

  it('can unpublish a published record', () => {
    const published = publication({ status: 'published' });
    expect(canUnpublish(published)).toBe(true);
    expect(approvalLapsed(published)).toBe(false);
  });
});
