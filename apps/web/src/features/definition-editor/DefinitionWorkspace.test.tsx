// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { definitionKinds } from './constants';
import { DefinitionWorkspace } from './DefinitionWorkspace';
import { checkStatuses, type DefinitionCheck } from './useDefinitionCheck';

vi.mock('./DefinitionEditor', () => ({
  DefinitionEditor: ({
    onChange,
    value,
  }: {
    onChange: (value: string) => void;
    value: string;
  }) => (
    <textarea
      aria-label="Definition"
      onChange={(event) => onChange(event.target.value)}
      value={value}
    />
  ),
}));

const renderWorkspace = (
  check: Partial<DefinitionCheck<unknown>> = {},
  readOnly = false,
) => {
  const onChange = vi.fn();
  render(
    <DefinitionWorkspace
      check={{ stale: false, status: checkStatuses.valid, ...check }}
      kind={definitionKinds.blueprint}
      onChange={onChange}
      onSave={vi.fn()}
      preview={<p>Preview content</p>}
      readOnly={readOnly}
      value="code: product"
    />,
  );
  return { onChange };
};
const edit = () =>
  fireEvent.change(screen.getByRole('textbox', { name: 'Definition' }), {
    target: { value: 'code: item' },
  });

beforeEach(() => {
  localStorage.clear();
});

describe('DefinitionWorkspace', () => {
  it('reports edits', () => {
    const { onChange } = renderWorkspace();
    edit();
    expect(onChange).toHaveBeenCalledWith('code: item');
  });

  it('ignores editor changes while read-only', () => {
    const { onChange } = renderWorkspace({}, true);
    edit();
    expect(onChange).not.toHaveBeenCalled();
  });

  it('shows the preview only once a definition has passed', () => {
    renderWorkspace({ status: checkStatuses.checking });
    expect(screen.queryByText('Preview content')).toBeNull();
  });

  it('keeps the last valid preview beside the current error', () => {
    renderWorkspace({
      error: 'Something is wrong',
      result: {},
      stale: true,
      status: checkStatuses.invalid,
    });
    expect(screen.getByRole('alert').textContent).toContain(
      'Something is wrong',
    );
    expect(screen.getByText('Preview content')).toBeTruthy();
  });

  it('hides and shows the preview', async () => {
    renderWorkspace({ result: {} });
    const region = screen.getByRole('region');
    await userEvent.click(
      screen.getByRole('button', { name: /hide preview/i }),
    );
    expect(region.hidden).toBe(true);
    await userEvent.click(
      screen.getByRole('button', { name: /show preview/i }),
    );
    expect(region.hidden).toBe(false);
  });
});
