// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ChannelChecksEditor } from './ChannelChecksEditor';
import { MAX_REQUIRED_RULE_CODES } from './constants';

const renderEditor = (
  requiredRuleCodes: readonly string[],
  ruleCodes: readonly string[] = [],
) => {
  const onChange = vi.fn();
  render(
    <ChannelChecksEditor
      disabled={false}
      onChange={onChange}
      requireValidRecord={false}
      requiredRuleCodes={requiredRuleCodes}
      ruleCodes={ruleCodes}
    />,
  );
  return { onChange };
};

const addCode = (code: string) => {
  const input = screen.getByRole('combobox');
  fireEvent.change(input, { target: { value: code } });
  fireEvent.keyDown(input, { key: 'Enter' });
};

afterEach(cleanup);

describe('ChannelChecksEditor', () => {
  it('applies required rule codes within the limit', () => {
    const { onChange } = renderEditor([]);
    addCode('has-sku');
    expect(onChange).toHaveBeenCalledWith({ required_rule_codes: ['has-sku'] });
  });

  it('does not apply codes beyond the limit and says why', () => {
    const full = Array.from(
      { length: MAX_REQUIRED_RULE_CODES },
      (_, index) => `rule-${index}`,
    );
    const { onChange } = renderEditor(full);
    addCode('one-too-many');
    expect(onChange).not.toHaveBeenCalled();
    expect(
      screen.getByText(
        `A channel can require at most ${MAX_REQUIRED_RULE_CODES} rules. Remove one before adding another.`,
      ),
    ).toBeTruthy();
  });

  it('keeps the required rules when the field is opened and left', async () => {
    const { onChange } = renderEditor(['has-sku'], ['has-price', 'has-sku']);
    const user = userEvent.setup();
    await user.click(screen.getByRole('combobox'));
    expect(screen.getAllByRole('option')).toHaveLength(2);
    await user.tab();
    expect(onChange).not.toHaveBeenCalled();
  });

  it('removes a required rule chosen again in the list', async () => {
    const { onChange } = renderEditor(['has-sku'], ['has-price', 'has-sku']);
    const user = userEvent.setup();
    await user.click(screen.getByRole('combobox'));
    await user.click(screen.getByRole('option', { name: 'has-sku' }));
    expect(onChange).toHaveBeenCalledWith({ required_rule_codes: [] });
  });
});
