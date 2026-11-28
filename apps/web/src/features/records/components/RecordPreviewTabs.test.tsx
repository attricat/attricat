// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import '../../../i18n';
import { recordPreviewTabs } from '../constants';
import { RecordPreviewTabs } from './RecordPreviewTabs';
import { CommentIcon, RecordIcon } from '../../../components/systemIcons';

const renderTabs = (comments: { count?: number; countLoading?: boolean }) =>
  render(
    <RecordPreviewTabs
      onChange={() => undefined}
      tabs={[
        {
          key: recordPreviewTabs.data,
          icon: RecordIcon,
          label: 'Data',
          content: null,
        },
        {
          key: recordPreviewTabs.comments,
          icon: CommentIcon,
          label: 'Comments',
          content: null,
          ...comments,
        },
      ]}
      value={recordPreviewTabs.data}
    />,
  );

afterEach(cleanup);

describe('RecordPreviewTabs', () => {
  it('shows a tab count in parentheses after its label', () => {
    renderTabs({ count: 3 });
    expect(screen.getByRole('tab', { name: 'Comments (3)' })).toBeTruthy();
  });

  it('leaves a zero count out', () => {
    renderTabs({ count: 0 });
    expect(screen.getByRole('tab', { name: 'Comments' })).toBeTruthy();
  });

  it('holds the count with a spinner while it loads', () => {
    renderTabs({ countLoading: true });
    const tab = screen.getByRole('tab', { name: 'Comments' });
    expect(tab.querySelector('.MuiCircularProgress-root')).toBeTruthy();
  });
});
