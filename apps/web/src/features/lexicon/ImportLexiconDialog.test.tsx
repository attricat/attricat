// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen } from '@testing-library/react';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import i18n from '../../i18n';
import { LEXICON_MANAGEMENT_NAMESPACE } from './constants';
import { ImportLexiconDialog } from './ImportLexiconDialog';

const lexiconYaml = (language: string) =>
  `format_version: 1\nlanguage: ${language}\nentries:\n  - key: Name\n    text: Nazwa\n`;

const renderDialog = () => {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ImportLexiconDialog onClose={vi.fn()} onImported={vi.fn()} />
    </QueryClientProvider>,
  );
  return document.querySelector<HTMLInputElement>('input[type="file"]')!;
};

const choose = (input: HTMLInputElement, file: File) =>
  fireEvent.change(input, { target: { files: [file] } });

beforeAll(() => i18n.loadNamespaces(LEXICON_MANAGEMENT_NAMESPACE));

describe('ImportLexiconDialog', () => {
  it('reads a YAML file', async () => {
    choose(renderDialog(), new File([lexiconYaml('pl')], 'lexicon.yaml'));
    expect(await screen.findByText(/lexicon\.yaml/)).toBeTruthy();
  });

  it('lets a corrected file be chosen again', async () => {
    const input = renderDialog();
    const clearValue = vi.spyOn(input, 'value', 'set');
    choose(input, new File(['language: ['], 'lexicon.yaml'));
    expect(await screen.findByRole('alert')).toBeTruthy();
    // A browser reports no change while the input still holds the same file.
    fireEvent.click(input);
    expect(clearValue).toHaveBeenLastCalledWith('');
    choose(input, new File([lexiconYaml('pl')], 'lexicon.yaml'));
    expect(await screen.findByText(/lexicon\.yaml/)).toBeTruthy();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('keeps the file chosen last when an earlier one is read later', async () => {
    const input = renderDialog();
    let finishReading: (text: string) => void = () => {};
    const slow = new File([], 'slow.yaml');
    slow.text = () =>
      new Promise((resolve) => {
        finishReading = resolve;
      });
    choose(input, slow);
    choose(input, new File([lexiconYaml('de')], 'latest.yaml'));
    expect(await screen.findByText(/latest\.yaml/)).toBeTruthy();
    finishReading(lexiconYaml('pl'));
    await new Promise((resolve) => setTimeout(resolve));
    expect(screen.queryByText(/slow\.yaml/)).toBeNull();
    expect(screen.getByText(/latest\.yaml/)).toBeTruthy();
  });
});
