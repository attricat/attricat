// @vitest-environment jsdom
import { useState } from 'react';
import { fireEvent, render, screen } from '@testing-library/react';
import { ThemeProvider } from '@mui/material';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { makeTheme } from '../../../app/theme';
import { BlueprintViewsPreview } from '../../blueprints/BlueprintViewsPreview';
import { ConfiguredColumnCell } from '../../explorer/ConfiguredColumnCell';
import type { RecordItem } from '../../records/api';
import { RecordView } from '../components/RecordView';
import { StarRatingEditor, StarRatingValue } from './starRatingControl';

const attribute = { code: 'score', value_type: 'integer' as const };
const display = { id: 'attricat.star_rating_display', version: 1, props: {} };

const star = (count: number) =>
  screen.getByRole('radio', { name: `${count} out of 10 stars` });
/** A pointer click; the rating ignores a click without coordinates. */
const click = (element: Element) =>
  fireEvent.click(element, { clientX: 1, clientY: 1 });

const Editor = ({
  initial = '',
  onChange,
  required,
}: {
  initial?: string;
  onChange?: (value: string) => void;
  required?: boolean;
}) => {
  const [value, setValue] = useState(initial);
  return (
    <StarRatingEditor
      attribute={attribute}
      disabled={false}
      onChange={(next) => {
        setValue(next);
        onChange?.(next);
      }}
      required={required}
      value={value}
    />
  );
};

describe('star rating components', () => {
  it.each(['light', 'dark'] as const)(
    'shows a rating as stars with its number in %s mode',
    (mode) => {
      render(
        <ThemeProvider theme={makeTheme(mode)}>
          <StarRatingValue attribute={attribute} value={7} />
        </ThemeProvider>,
      );
      expect(
        screen.getByRole('img', { name: '7 out of 10 stars' }),
      ).toBeTruthy();
      expect(screen.getByText('7 / 10')).toBeTruthy();
    },
  );

  it('shows zero as a rating and a missing value as not set', () => {
    const { rerender } = render(
      <StarRatingValue attribute={attribute} value={0} />,
    );
    expect(screen.getByRole('img', { name: '0 out of 10 stars' })).toBeTruthy();
    rerender(<StarRatingValue attribute={attribute} value={null} />);
    expect(screen.getByText('Not set')).toBeTruthy();
    expect(screen.queryByRole('img')).toBeNull();
  });

  it('keeps a value outside the scale readable as text', () => {
    render(<StarRatingValue attribute={attribute} value={[3, 42]} />);
    expect(screen.getByRole('img', { name: '3 out of 10 stars' })).toBeTruthy();
    expect(screen.getByText('42')).toBeTruthy();
    expect(screen.getAllByRole('img')).toHaveLength(1);
  });

  it('sets the clicked number of stars', () => {
    const onChange = vi.fn();
    render(<Editor onChange={onChange} />);
    expect(screen.getByText('Not set')).toBeTruthy();
    expect(screen.getAllByRole('radio')).toHaveLength(11);
    click(star(7));
    expect(onChange).toHaveBeenLastCalledWith('7');
    expect(star(7)).toHaveProperty('checked', true);
    expect(screen.getByText('7 / 10')).toBeTruthy();
    click(star(10));
    expect(onChange).toHaveBeenLastCalledWith('10');
  });

  it('sets zero when the current rating is clicked again', () => {
    const onChange = vi.fn();
    render(<Editor initial="4" onChange={onChange} />);
    click(star(4));
    expect(onChange).toHaveBeenLastCalledWith('0');
    expect(screen.getByText('0 / 10')).toBeTruthy();
  });

  it('unsets an optional rating with its clear button', () => {
    const onChange = vi.fn();
    render(<Editor initial="0" onChange={onChange} />);
    const clear = screen.getByRole('button', { name: 'Clear rating of score' });
    fireEvent.click(clear);
    expect(onChange).toHaveBeenLastCalledWith('');
    expect(screen.getByText('Not set')).toBeTruthy();
    expect(clear).toHaveProperty('disabled', true);
  });

  it('offers no clear button for a required rating', () => {
    render(<Editor initial="3" required />);
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('reports a stored value outside the scale and replaces it on a click', () => {
    const onChange = vi.fn();
    render(<Editor initial="42" onChange={onChange} />);
    expect(screen.getByText('42')).toBeTruthy();
    expect(
      screen.getByText('Choose a whole number of stars from 0 to 10.'),
    ).toBeTruthy();
    click(star(9));
    expect(onChange).toHaveBeenLastCalledWith('9');
    expect(
      screen.queryByText('Choose a whole number of stars from 0 to 10.'),
    ).toBeNull();
  });

  it('blocks every input path when disabled', () => {
    const onChange = vi.fn();
    render(
      <StarRatingEditor
        attribute={attribute}
        disabled
        onChange={onChange}
        value="5"
      />,
    );
    expect(star(8)).toHaveProperty('disabled', true);
    expect(
      screen.getByRole('button', { name: 'Clear rating of score' }),
    ).toHaveProperty('disabled', true);
    click(star(8));
    expect(onChange).not.toHaveBeenCalled();
  });

  it('displays stars for a configured detail field', () => {
    render(
      <RecordView
        attributes={[attribute]}
        values={{ score: { value: 6 } }}
        view={{
          type: 'stack',
          children: [{ type: 'field', field: 'score', component: display }],
        }}
      />,
    );
    expect(screen.getByRole('img', { name: '6 out of 10 stars' })).toBeTruthy();
    expect(screen.queryByRole('spinbutton')).toBeNull();
  });

  it('previews editing and configured table columns with the same value', () => {
    render(
      // The sandbox's field diagnostics read the session.
      <QueryClientProvider client={new QueryClient()}>
        <BlueprintViewsPreview
          attributes={[attribute]}
          views={{
            detail: {
              type: 'stack',
              children: [{ type: 'field', field: 'score', component: display }],
            },
            table: {
              type: 'table',
              columns: [{ field: 'score', label: 'Score', renderer: display }],
            },
          }}
        />
      </QueryClientProvider>,
    );
    click(star(8));
    fireEvent.click(screen.getByRole('tab', { name: 'Explorer table' }));
    expect(screen.getByText('Score')).toBeTruthy();
    expect(screen.getByRole('img', { name: '8 out of 10 stars' })).toBeTruthy();
  });

  it('renders projected ratings in explorer', () => {
    render(
      <ConfiguredColumnCell
        attribute={attribute}
        column={{
          field: 'review.score',
          renderer: display,
          sortable: false,
          relationshipSortBlocked: false,
        }}
        record={
          {
            table_values: { 'review.score': [2, 9] },
          } as unknown as RecordItem
        }
        extension={undefined}
      />,
    );
    expect(screen.getAllByRole('img')).toHaveLength(2);
  });
});
