// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ApiRequestError } from '../../api/request';
import { beginTotpEnrolment, confirmTotpEnrolment } from './api';
import { TotpEnrolment } from './TwoStepEnrolment';

vi.mock('./api', () => ({
  beginTotpEnrolment: vi.fn(),
  confirmTotpEnrolment: vi.fn(),
}));

const codes = Array.from(
  { length: 10 },
  (_, index) => `abcd-efgh-jkmn-pq${index.toString().padStart(2, '0')}`,
);

const renderEnrolment = () => {
  const onEnabled = vi.fn();
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { mutations: { retry: false } } })
      }
    >
      <TotpEnrolment onEnabled={onEnabled} />
    </QueryClientProvider>,
  );
  return onEnabled;
};

describe('setting up two-step login', () => {
  afterEach(() => vi.clearAllMocks());

  it('shows the key, confirms a code and shows the recovery codes once', async () => {
    const user = userEvent.setup();
    vi.mocked(beginTotpEnrolment).mockResolvedValue({
      secret: 'JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP',
      otpauth_uri: 'otpauth://totp/Attricat:ada%40example.test?secret=JBSW',
    });
    vi.mocked(confirmTotpEnrolment)
      .mockRejectedValueOnce(
        new ApiRequestError(422, 'wrong', 'two_step_code_invalid'),
      )
      .mockResolvedValueOnce({ recovery_codes: codes });
    const onEnabled = renderEnrolment();
    await user.click(
      screen.getByRole('button', { name: 'Set up two-step login' }),
    );
    expect(
      await screen.findByText('JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP'),
    ).toBeTruthy();
    expect(
      screen
        .getByRole('link', { name: 'Open in authenticator app' })
        .getAttribute('href'),
    ).toMatch(/^otpauth:\/\/totp\//);
    const code = screen.getByRole('textbox', { name: 'Authentication code' });
    await user.type(code, '000000');
    await user.click(screen.getByRole('button', { name: 'Turn on' }));
    expect(
      await screen.findByText(
        'That code is not valid. Check it and try again.',
      ),
    ).toBeTruthy();
    await user.clear(code);
    await user.type(code, ' 123456 ');
    await user.click(screen.getByRole('button', { name: 'Turn on' }));
    await waitFor(() =>
      expect(confirmTotpEnrolment).toHaveBeenLastCalledWith('123456'),
    );
    const list = await screen.findByRole('list', { name: 'Recovery codes' });
    expect(list.querySelectorAll('li')).toHaveLength(codes.length);
    expect(onEnabled).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'I have saved them' }));
    expect(onEnabled).toHaveBeenCalled();
  });
});
