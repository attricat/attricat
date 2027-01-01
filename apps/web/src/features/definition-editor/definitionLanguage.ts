import type { Monaco } from '@monaco-editor/react';
import type {
  editor,
  languages,
  MarkerSeverity,
  Position,
} from 'monaco-editor';
import i18n from '../../i18n';
import {
  claimYamlOutline,
  yamlLanguageId,
} from '../../components/yamlLanguage';
import { scanYaml } from '../../components/yamlOutline';
import {
  attributesKey,
  diagnosticsOwner,
  referenceDiagnosticsOwner,
  serverDiagnosticsOwner,
  type DefinitionKind,
} from './constants';
import { definitionCompletions } from './definitionCompletions';
import { definitionDiagnostics } from './definitionDiagnostics';
import type { DefinitionFix } from './definitionFixes';
import { definitionHover } from './definitionHover';
import {
  declaredNameAt,
  nameUsages,
  renamedText,
  renameProblem,
} from './definitionNames';
import type { DefinitionReferences } from './definitionReferences';
import { definitionSymbols } from './definitionSymbols';
import {
  referenceAt,
  referenceDeclaration,
  referenceHover,
  referenceLink,
  referenceValues,
  unknownReferences,
} from './definitionReferenceTargets';
import type { TextRange } from '../../components/yamlOutline';
import { unselectedIncludeAttributes } from './unselectedIncludeAttributes';
import {
  toRange,
  toCompletionItem,
  toDocumentSymbol,
} from './definitionMonacoItems';

export type DefinitionModelConfig = {
  kind: DefinitionKind;
  references: DefinitionReferences;
  /**
   * Attribute codes of the revision being revised, which records store
   * values under, so renaming them is refused.
   */
  savedAttributeCodes?: readonly string[];
};

/**
 * Providers are registered once per Monaco instance for the shared YAML
 * language and read each model's current configuration through this map, so
 * plain YAML editors (such as the revision diff) stay unaffected.
 */
const modelConfigs = new WeakMap<
  editor.ITextModel,
  { current: DefinitionModelConfig }
>();

const registeredInstances = new WeakSet<Monaco>();

type LocatedFix = { fix: DefinitionFix; marker: editor.IMarkerData };

/** Quick fixes for each model's current client-side markers. */
const modelFixes = new WeakMap<editor.ITextModel, LocatedFix[]>();

/** Quick fixes for the markers that depend on workspace lookups. */
const modelReferenceFixes = new WeakMap<editor.ITextModel, LocatedFix[]>();

const quickFixKind = 'quickfix';

const sameMarker = (left: editor.IMarkerData, right: editor.IMarkerData) =>
  left.message === right.message &&
  left.startLineNumber === right.startLineNumber &&
  left.startColumn === right.startColumn &&
  left.endLineNumber === right.endLineNumber &&
  left.endColumn === right.endColumn;

const triggerCharacters = ['"', "'", '.', '[', ' ', ',', '{'];

const registerProviders = (monaco: Monaco) => {
  if (registeredInstances.has(monaco)) return;
  registeredInstances.add(monaco);
  monaco.languages.registerCompletionItemProvider(yamlLanguageId, {
    provideCompletionItems: async (
      model: editor.ITextModel,
      position: Position,
    ) => {
      const config = modelConfigs.get(model)?.current;
      if (!config) return { suggestions: [] };
      const suggestions = await definitionCompletions({
        kind: config.kind,
        offset: model.getOffsetAt(position),
        references: config.references,
        text: model.getValue(),
      });
      return {
        suggestions: suggestions.map((suggestion) =>
          toCompletionItem(monaco, model, suggestion),
        ),
      };
    },
    triggerCharacters,
  });
  monaco.languages.registerCodeActionProvider(yamlLanguageId, {
    provideCodeActions: (
      model: editor.ITextModel,
      _range: unknown,
      context: languages.CodeActionContext,
    ) => {
      const fixes = [
        ...(modelFixes.get(model) ?? []),
        ...(modelReferenceFixes.get(model) ?? []),
      ];
      const actions = context.markers.flatMap((marker) =>
        fixes
          .filter((candidate) => sameMarker(candidate.marker, marker))
          .map(({ fix }): languages.CodeAction => ({
            diagnostics: [marker],
            edit: {
              edits: fix.edits.map(({ range, text }) => ({
                resource: model.uri,
                textEdit: { range: toRange(monaco, model, range), text },
                versionId: model.getVersionId(),
              })),
            },
            isPreferred: true,
            kind: quickFixKind,
            title: fix.title,
          })),
      );
      return { actions, dispose: () => {} };
    },
  });
  monaco.languages.registerHoverProvider(yamlLanguageId, {
    provideHover: async (model: editor.ITextModel, position: Position) => {
      const config = modelConfigs.get(model)?.current;
      if (!config) return undefined;
      const text = model.getValue();
      const offset = model.getOffsetAt(position);
      const outline = scanYaml(text);
      const target = referenceAt(config.kind, outline, offset);
      if (target) {
        const contents = await referenceHover(
          { outline, references: config.references },
          target,
        );
        return (
          contents && {
            contents: contents.map((value) => ({ value })),
            range: toRange(monaco, model, target.range),
          }
        );
      }
      const hover = definitionHover(config.kind, text, offset);
      return (
        hover && {
          contents: hover.contents.map((value) => ({ value })),
          range: toRange(monaco, model, hover.range),
        }
      );
    },
  });
  monaco.languages.registerDefinitionProvider(yamlLanguageId, {
    provideDefinition: (model: editor.ITextModel, position: Position) => {
      const config = modelConfigs.get(model)?.current;
      if (!config) return undefined;
      const outline = scanYaml(model.getValue());
      const target = referenceAt(
        config.kind,
        outline,
        model.getOffsetAt(position),
      );
      const declared = target && referenceDeclaration(outline, target);
      return (
        declared && {
          range: toRange(monaco, model, declared),
          uri: model.uri,
        }
      );
    },
  });
  // The declared name at the cursor, where each use of it is, and which use
  // the cursor is on.
  const usagesAt = (model: editor.ITextModel, position: Position) => {
    const config = modelConfigs.get(model)?.current;
    if (!config) return undefined;
    const text = model.getValue();
    const outline = scanYaml(text);
    const offset = model.getOffsetAt(position);
    const declared = declaredNameAt(config.kind, text, outline, offset);
    if (!declared) return undefined;
    const usages = nameUsages(config.kind, text, outline, declared);
    return {
      config,
      declared,
      current:
        usages.find(({ end, start }) => offset >= start && offset <= end) ??
        declared.declaration,
      outline,
      ranges: usages.map((range) => toRange(monaco, model, range)),
      usages,
    };
  };
  monaco.languages.registerReferenceProvider(yamlLanguageId, {
    provideReferences: (model: editor.ITextModel, position: Position) =>
      usagesAt(model, position)?.ranges.map((range) => ({
        range,
        uri: model.uri,
      })) ?? [],
  });
  monaco.languages.registerDocumentHighlightProvider(yamlLanguageId, {
    // Elsewhere Monaco keeps highlighting the word under the cursor.
    provideDocumentHighlights: (model: editor.ITextModel, position: Position) =>
      usagesAt(model, position)?.ranges.map((range) => ({ range })),
  });
  monaco.languages.registerRenameProvider(yamlLanguageId, {
    provideRenameEdits: (
      model: editor.ITextModel,
      position: Position,
      newName: string,
    ) => {
      const usages = usagesAt(model, position);
      if (!usages) return undefined;
      const { outline } = usages;
      const problem = renameProblem(outline, usages.declared, newName);
      if (problem) return { edits: [], rejectReason: problem };
      return {
        edits: usages.usages.map((usage) => ({
          resource: model.uri,
          textEdit: {
            range: toRange(monaco, model, usage),
            text: renamedText(outline, usage, newName),
          },
          versionId: model.getVersionId(),
        })),
      };
    },
    resolveRenameLocation: (model: editor.ITextModel, position: Position) => {
      const usages = usagesAt(model, position);
      if (!usages)
        return {
          range: new monaco.Range(
            position.lineNumber,
            position.column,
            position.lineNumber,
            position.column,
          ),
          rejectReason: i18n.t('definitionEditor.rename.nothingToRename'),
          text: '',
        };
      const { config, current, declared } = usages;
      const saved =
        declared.table === attributesKey &&
        config.savedAttributeCodes?.includes(declared.name);
      return {
        range: toRange(monaco, model, current),
        rejectReason: saved
          ? i18n.t('definitionEditor.rename.savedAttribute', {
              code: declared.name,
            })
          : undefined,
        text: declared.name,
      };
    },
  });
  monaco.languages.registerDocumentSymbolProvider(yamlLanguageId, {
    provideDocumentSymbols: (model: editor.ITextModel) =>
      modelConfigs.has(model)
        ? definitionSymbols(model.getValue()).map((symbol) =>
            toDocumentSymbol(monaco, model, symbol),
          )
        : [],
  });
  monaco.languages.registerLinkProvider(yamlLanguageId, {
    provideLinks: async (model: editor.ITextModel) => {
      const config = modelConfigs.get(model)?.current;
      if (!config) return { links: [] };
      const outline = scanYaml(model.getValue());
      const context = { outline, references: config.references };
      const links = await Promise.all(
        referenceValues(config.kind, outline).map(async (target) => {
          const link = await referenceLink(context, target);
          return (
            link && {
              range: toRange(monaco, model, target.range),
              tooltip: link.tooltip,
              url: new URL(link.url, window.location.origin).href,
            }
          );
        }),
      );
      return { links: links.filter((link) => link !== undefined) };
    },
  });
};

/**
 * Enables definition completions and hovers for a model. The returned
 * function detaches it and clears its diagnostics.
 */
export const attachDefinitionModel = (
  monaco: Monaco,
  model: editor.ITextModel,
  config: { current: DefinitionModelConfig },
) => {
  registerProviders(monaco);
  modelConfigs.set(model, config);
  // Definitions are outlined by attribute and view, not by YAML structure.
  const releaseOutline = claimYamlOutline(model);
  return () => {
    releaseOutline();
    modelConfigs.delete(model);
    modelFixes.delete(model);
    modelReferenceFixes.delete(model);
    if (!model.isDisposed()) {
      monaco.editor.setModelMarkers(model, diagnosticsOwner, []);
      monaco.editor.setModelMarkers(model, serverDiagnosticsOwner, []);
      monaco.editor.setModelMarkers(model, referenceDiagnosticsOwner, []);
    }
  };
};

const errorMarker = (
  monaco: Monaco,
  model: editor.ITextModel,
  { message, range }: { message: string; range: TextRange },
  severity: MarkerSeverity = monaco.MarkerSeverity.Error,
): editor.IMarkerData => {
  const { startLineNumber, startColumn, endLineNumber, endColumn } = toRange(
    monaco,
    model,
    range,
  );
  return {
    endColumn,
    endLineNumber,
    message,
    severity,
    startColumn,
    startLineNumber,
  };
};

export const updateDefinitionDiagnostics = (
  monaco: Monaco,
  model: editor.ITextModel,
  kind: DefinitionKind,
) => {
  if (model.isDisposed()) return;
  const located = definitionDiagnostics(kind, model.getValue()).map(
    (diagnostic) => ({
      fix: diagnostic.fix,
      marker: errorMarker(monaco, model, diagnostic),
    }),
  );
  modelFixes.set(
    model,
    located.flatMap(({ fix, marker }) => (fix ? [{ fix, marker }] : [])),
  );
  monaco.editor.setModelMarkers(
    model,
    diagnosticsOwner,
    located.map(({ marker }) => marker),
  );
  void updateReferenceDiagnostics(monaco, model, kind);
};

/** Warns about references to blueprints, roles, or contexts that do not exist. */
const updateReferenceDiagnostics = async (
  monaco: Monaco,
  model: editor.ITextModel,
  kind: DefinitionKind,
) => {
  const config = modelConfigs.get(model)?.current;
  if (!config) return;
  const version = model.getVersionId();
  const outline = scanYaml(model.getValue());
  const [unknown, hints] = await Promise.all([
    unknownReferences(kind, { outline, references: config.references }),
    unselectedIncludeAttributes(kind, outline, config.references),
  ]);
  if (model.isDisposed() || model.getVersionId() !== version) return;
  const located = hints.map((hint) => ({
    fix: hint.fix,
    marker: errorMarker(monaco, model, hint, monaco.MarkerSeverity.Info),
  }));
  modelReferenceFixes.set(
    model,
    located.flatMap(({ fix, marker }) => (fix ? [{ fix, marker }] : [])),
  );
  monaco.editor.setModelMarkers(model, referenceDiagnosticsOwner, [
    ...unknown.map((diagnostic) =>
      errorMarker(monaco, model, diagnostic, monaco.MarkerSeverity.Warning),
    ),
    ...located.map(({ marker }) => marker),
  ]);
};

/** Marks where the server's save check failed, or clears the mark. */
export const updateServerDiagnostic = (
  monaco: Monaco,
  model: editor.ITextModel,
  error: { message: string; range: TextRange } | undefined,
) => {
  if (model.isDisposed()) return;
  if (!error) {
    monaco.editor.setModelMarkers(model, serverDiagnosticsOwner, []);
    return;
  }
  monaco.editor.setModelMarkers(model, serverDiagnosticsOwner, [
    errorMarker(monaco, model, error),
  ]);
};
