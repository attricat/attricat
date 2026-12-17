// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { useSignInLookups } from './useSignInLookups';

afterEach(() => vi.unstubAllGlobals());

const Form = () => (useSignInLookups().pending ? null : <p>Form</p>);
const Page = () => (useSignInLookups().pending ? null : <Form />);

it('stays settled after failed lookups when the form mounts', async () => {
  const fetchMock = vi.fn().mockRejectedValue(new Error('offline'));
  vi.stubGlobal('fetch', fetchMock);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Page />
    </QueryClientProvider>,
  );
  expect(await screen.findByText('Form')).toBeTruthy();
  // One request each for the settings and the sample accounts.
  expect(fetchMock).toHaveBeenCalledTimes(2);
});
