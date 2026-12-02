import type { Monaco } from '@monaco-editor/react';
import type { editor, languages } from 'monaco-editor';
import {
  suggestionKinds,
  type DefinitionSuggestion,
  type SuggestionKind,
} from './definitionCompletions';
import {
  definitionSymbolKinds,
  type DefinitionSymbol,
  type DefinitionSymbolKind,
} from './definitionSymbols';
import type { TextRange } from '../../components/yamlOutline';

const triggerSuggestCommand = 'editor.action.triggerSuggest';

const completionKind = (
  monaco: Monaco,
  kind: SuggestionKind,
): languages.CompletionItemKind => {
  const kinds = monaco.languages.CompletionItemKind;
  switch (kind) {
    case suggestionKinds.property:
      return kinds.Property;
    case suggestionKinds.reference:
      return kinds.Reference;
    case suggestionKinds.section:
      return kinds.Module;
    case suggestionKinds.variant:
      return kinds.Struct;
    case suggestionKinds.value:
      return kinds.EnumMember;
  }
};

export const toRange = (
  monaco: Monaco,
  model: editor.ITextModel,
  range: TextRange,
) => {
  const start = model.getPositionAt(range.start);
  const end = model.getPositionAt(range.end);
  return new monaco.Range(
    start.lineNumber,
    start.column,
    end.lineNumber,
    end.column,
  );
};

export const toCompletionItem = (
  monaco: Monaco,
  model: editor.ITextModel,
  suggestion: DefinitionSuggestion,
): languages.CompletionItem => ({
  command: suggestion.triggerSuggest
    ? { id: triggerSuggestCommand, title: '' }
    : undefined,
  detail: suggestion.detail,
  documentation: suggestion.documentation
    ? { value: suggestion.documentation }
    : undefined,
  filterText: suggestion.filterText,
  insertText: suggestion.insertText,
  insertTextRules: suggestion.snippet
    ? monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet
    : undefined,
  kind: completionKind(monaco, suggestion.kind),
  label: suggestion.label,
  range: toRange(monaco, model, suggestion.range),
  sortText: suggestion.sortText,
});

const symbolKind = (
  monaco: Monaco,
  kind: DefinitionSymbolKind,
): languages.SymbolKind => {
  const kinds = monaco.languages.SymbolKind;
  switch (kind) {
    case definitionSymbolKinds.array:
      return kinds.Array;
    case definitionSymbolKinds.item:
      return kinds.Struct;
    case definitionSymbolKinds.object:
      return kinds.Module;
    case definitionSymbolKinds.property:
      return kinds.Property;
  }
};

export const toDocumentSymbol = (
  monaco: Monaco,
  model: editor.ITextModel,
  symbol: DefinitionSymbol,
): languages.DocumentSymbol => ({
  children: symbol.children.map((child) =>
    toDocumentSymbol(monaco, model, child),
  ),
  detail: symbol.detail ?? '',
  kind: symbolKind(monaco, symbol.kind),
  name: symbol.name,
  range: toRange(monaco, model, symbol.range),
  selectionRange: toRange(monaco, model, symbol.selectionRange),
  tags: [],
});
