// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { LoginLayout } from './LoginLayout';
import { randomHint, signInHints } from './hints/hints';

vi.mock('../../components/LanguageSwitcher', () => ({
  LanguageSwitcher: () => null,
}));

const stubWindow = (wide: boolean) =>
  vi.stubGlobal('matchMedia', () => ({
    addEventListener: () => undefined,
    matches: wide,
    removeEventListener: () => undefined,
  }));

describe('LoginLayout', () => {
  afterEach(() => vi.unstubAllGlobals());

  it.each(signInHints.map((hint, index) => ({ index, ...hint })))(
    'shows only the $id hint, with its diagram, when it is picked',
    async ({ index }) => {
      stubWindow(true);
      vi.spyOn(Math, 'random').mockReturnValue(index / signInHints.length);
      render(<LoginLayout>form</LoginLayout>);
      const region = await screen.findByRole('region', { name: 'Hint' });
      expect(region.querySelectorAll('h2')).toHaveLength(1);
      expect(region.querySelectorAll('svg[role="img"][viewBox]').length).toBe(
        // The diagram and the link's new-tab icon.
        2,
      );
      // A missing translation would show its key.
      expect(region.textContent).not.toMatch(
        new RegExp(`${randomHint().id}\\.|samples\\.|translation:`),
      );
    },
  );

  it('leaves the hints out of narrow windows', () => {
    stubWindow(false);
    render(<LoginLayout>form</LoginLayout>);
    expect(screen.getByText('form')).toBeTruthy();
    expect(screen.queryByRole('region')).toBeNull();
    expect(screen.getByRole('link', { name: /Documentation/ })).toBeTruthy();
  });
});
