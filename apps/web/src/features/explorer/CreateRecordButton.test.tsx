// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { CreateRecordButton } from './CreateRecordButton';

const access = vi.hoisted(() => ({ write: true }));
vi.mock('../auth/useCan', () => ({ useCan: () => access.write }));

vi.mock('../../components/RouterLink', () => ({
  RouterButton: ({
    children,
    search,
    to,
  }: {
    children: ReactNode;
    search: Record<string, unknown>;
    to: string;
  }) => (
    <button data-search={JSON.stringify(search)} data-to={to}>
      {children}
    </button>
  ),
}));

describe('CreateRecordButton', () => {
  it('opens the create form on the blueprint, kept there when locked', () => {
    render(
      <CreateRecordButton
        blueprint="product"
        blueprintName="Product"
        locked
        variant="outlined"
      />,
    );
    const button = screen.getByRole('button', { name: 'Create Product' });
    expect(button.getAttribute('data-to')).toBe('/records/new');
    expect(JSON.parse(button.getAttribute('data-search')!)).toEqual({
      blueprint: 'product',
      locked: true,
    });
  });

  it('renders nothing for people who may not write records', () => {
    access.write = false;
    try {
      const { container } = render(
        <CreateRecordButton
          blueprint="product"
          blueprintName="Product"
          locked={false}
          variant="outlined"
        />,
      );
      expect(container.textContent).toBe('');
    } finally {
      access.write = true;
    }
  });
});
