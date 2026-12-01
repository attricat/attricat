// @vitest-environment jsdom
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import type { ReactNode } from 'react';
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../../i18n';
import { targetReferenceSettings } from './constants';
import { ReferenceWarningsAlert } from './ReferenceWarningsAlert';
import type { ReferenceWarning } from './schemas';

/** Renders `children` in a router that knows the blueprint page route. */
const renderInRouter = (children: ReactNode) => {
  const rootRoute = createRootRoute();
  const router = createRouter({
    history: createMemoryHistory({ initialEntries: ['/'] }),
    routeTree: rootRoute.addChildren([
      createRoute({
        getParentRoute: () => rootRoute,
        path: '/',
        component: () => children,
      }),
      createRoute({
        getParentRoute: () => rootRoute,
        path: '/manage/blueprints/$blueprintId',
      }),
    ]),
  });
  return render(<RouterProvider router={router} />);
};

const issueId = '123e4567-e89b-12d3-a456-426614174020';
const warning: ReferenceWarning = {
  blueprint_id: issueId,
  blueprint_code: 'issue',
  blueprint_name: 'Issue',
  attribute_code: 'stock_item',
  setting: targetReferenceSettings.pickerFilter,
  message:
    "relationship attribute 'stock_item' has an invalid picker_filter: 'quantity' is not an attribute of 'stock_item'",
};

describe('reference warnings', () => {
  it('names each relationship whose picker the revision no longer fits', async () => {
    renderInRouter(<ReferenceWarningsAlert version={3} warnings={[warning]} />);
    const link = await screen.findByRole('link', { name: 'Issue' });
    expect(link.getAttribute('href')).toBe(`/manage/blueprints/${issueId}`);
    expect(screen.getByText('stock_item')).toBeTruthy();
    expect(screen.getByText(/Revision 3 was published/)).toBeTruthy();
    expect(screen.getByRole('listitem').getAttribute('title')).toBe(
      warning.message,
    );
  });

  it('shows nothing without warnings', () => {
    const { container } = render(
      <ReferenceWarningsAlert version={3} warnings={[]} />,
    );
    expect(container.textContent).toBe('');
  });
});
