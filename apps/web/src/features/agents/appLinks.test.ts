import { describe, expect, it } from 'vitest';
import { isAppLink } from './appLinks';

const id = '123e4567-e89b-12d3-a456-426614174000';

describe('isAppLink', () => {
  it('accepts the pages the agent links to', () => {
    for (const url of [
      `/records/${id}`,
      `/explore?savedView=${id}`,
      `/manage/blueprints/${id}`,
      `/manage/blueprints/${id}?tab=migrations`,
      `/manage/blueprints/${id}?tab=revisionHistory`,
      `/manage/blueprints/${id}/revisions/3`,
      '/manage/rules/findings',
      '/manage/data-health',
      '/manage/workspace/agent',
      '/explore',
    ]) {
      expect(isAppLink(url), url).toBe(true);
    }
  });

  it('rejects other addresses', () => {
    for (const url of [
      'https://example.com',
      '//example.com/manage/data-health',
      `/manage/blueprints/${id}?tab=elsewhere`,
      `/manage/blueprints/${id}/revisions/0`,
      '/manage/data-health?next=https://example.com',
      '/manage/unknown',
    ]) {
      expect(isAppLink(url), url).toBe(false);
    }
  });
});
