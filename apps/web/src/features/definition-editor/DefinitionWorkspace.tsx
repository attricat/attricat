import { Box, Stack } from '@mui/material';
import type { editor } from 'monaco-editor';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';
import { useTranslation } from 'react-i18next';
import { definitionEditorHeight, type DefinitionKind } from './constants';
import { DefinitionCheckChip } from './DefinitionCheckChip';
import { DefinitionEditor } from './DefinitionEditor';
import type { ReferenceAttribute } from './definitionReferences';
import { locateDefinitionError } from './definitionErrorLocation';
import { DefinitionFoldControls } from './DefinitionFoldControls';
import { DefinitionInsertMenu } from './DefinitionInsertMenu';
import {
  definitionSplitGrid,
  useDefinitionLayout,
  type DefinitionLayoutState,
} from './definitionLayout';
import { DefinitionOutlineButton } from './DefinitionOutlineButton';
import { DefinitionPreviewPanel } from './DefinitionPreviewPanel';
import { DefinitionPreviewToggle } from './DefinitionPreviewToggle';
import { DefinitionProblemsButton } from './DefinitionProblemsButton';
import { DefinitionSplitHandle } from './DefinitionSplitHandle';
import type { RevealDefinition } from './definitionReveal';
import {
  revealDefinitionTarget,
  revealSelectionSource,
  type MountedEditor,
} from './revealDefinitionTarget';
import type { DefinitionTarget } from './definitionNavigation';
import { updateServerDiagnostic } from './definitionLanguage';
import { snippetEdit, type DefinitionSnippet } from './definitionSnippets';
import type { DefinitionCheck } from './useDefinitionCheck';

const lineOf = (text: string, offset: number) =>
  text.slice(0, offset).split('\n').length;

const firstLineEnd = (text: string) => {
  const end = text.indexOf('\n');
  return end < 0 ? text.length : end;
};

/**
 * The shared editing surface for blueprint, reusable attribute and rule
 * definitions: Insert and fold controls, the server's save check, and a live
 * preview of the last definition that passed it.
 */
export const DefinitionWorkspace = ({
  check,
  kind,
  layout: sharedLayout,
  onChange,
  onSave,
  preview,
  readOnly,
  revealOnMount,
  savedAttributeCodes,
  scopeAttributes,
  toolbar,
  value,
}: {
  check: DefinitionCheck<unknown>;
  kind: DefinitionKind;
  /** The layout of the editor this one switches with, to keep it. */
  layout?: DefinitionLayoutState;
  onChange: (value: string) => void;
  /** Runs on Ctrl+S or Command+S. */
  onSave: () => void;
  /** Renders the last valid definition; omitted until one exists. */
  preview: ReactNode;
  readOnly: boolean;
  /** A place to show once the editor is ready, as the visual editor asks. */
  revealOnMount?: DefinitionTarget;
  /** Attribute codes of the revision being revised, kept from renames. */
  savedAttributeCodes?: readonly string[];
  /** Attributes the definition refers to without declaring them. */
  scopeAttributes?: readonly ReferenceAttribute[];
  /** Extra toolbar actions placed before the Insert menu. */
  toolbar?: ReactNode;
  value: string;
}) => {
  const { t } = useTranslation();
  const [mounted, setMounted] = useState<MountedEditor>();
  // A place the visual editor asked to see is where the preview starts.
  const [cursor, setCursor] = useState(revealOnMount?.focus.start);
  const ownLayout = useDefinitionLayout();
  const layout = sharedLayout ?? ownLayout;
  // Monaco keeps commands registered on mount, so they read the latest
  // handlers through refs instead of capturing stale ones.
  const handlers = useRef({ onChange, onSave, readOnly });
  useLayoutEffect(() => {
    handlers.current = { onChange, onSave, readOnly };
  });
  const errorRange = useMemo(
    () =>
      check.serverMessage === undefined
        ? undefined
        : locateDefinitionError(value, check.serverMessage),
    [check.serverMessage, value],
  );
  const errorLine = errorRange && lineOf(value, errorRange.start);

  useEffect(() => {
    const model = mounted?.editor.getModel();
    if (!mounted || !model) return;
    updateServerDiagnostic(
      mounted.monaco,
      model,
      check.error === undefined
        ? undefined
        : {
            message: check.error,
            // An error that names no place marks the first line.
            range: errorRange ?? { end: firstLineEnd(value), start: 0 },
          },
    );
  }, [check.error, errorRange, mounted, value]);

  const showError = () => {
    if (!mounted || !errorRange) return;
    const model = mounted.editor.getModel();
    if (!model) return;
    const position = model.getPositionAt(errorRange.start);
    mounted.editor.setPosition(position);
    mounted.editor.revealLineInCenter(position.lineNumber);
    mounted.editor.focus();
  };

  const reveal = useMemo<RevealDefinition | undefined>(
    () => mounted && ((target) => revealDefinitionTarget(mounted, target)),
    [mounted],
  );
  // A place the visual editor asked to see, once the editor is ready.
  useEffect(() => {
    if (mounted && revealOnMount)
      revealDefinitionTarget(mounted, revealOnMount);
  }, [mounted, revealOnMount]);

  const insert = (snippet: DefinitionSnippet) => {
    const model = mounted?.editor.getModel();
    if (!mounted || !model) return;
    const text = model.getValue();
    const edit = snippetEdit(text, snippet);
    const start = model.getPositionAt(edit.offset);
    const end = model.getPositionAt(edit.replaceEnd ?? edit.offset);
    mounted.editor.focus();
    mounted.editor.setSelection(
      new mounted.monaco.Selection(
        start.lineNumber,
        start.column,
        end.lineNumber,
        end.column,
      ),
    );
    // The snippet is already indented for where it goes; Monaco would
    // otherwise indent its lines again like the line it is inserted on.
    mounted.editor
      .getContribution<
        {
          insert: (
            template: string,
            options: { adjustWhitespace: boolean },
          ) => void;
        } & editor.IEditorContribution
      >('snippetController2')
      ?.insert(edit.insertText, { adjustWhitespace: false });
    mounted.editor.revealLineInCenter(
      mounted.editor.getPosition()?.lineNumber ?? start.lineNumber,
    );
  };

  return (
    <Box sx={{ mt: 3 }}>
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', flexWrap: 'wrap', mb: 1, rowGap: 1 }}
      >
        {toolbar}
        <DefinitionInsertMenu
          definition={value}
          disabled={readOnly || !mounted}
          kind={kind}
          onInsert={insert}
        />
        <DefinitionOutlineButton editor={mounted?.editor} />
        <DefinitionFoldControls editor={mounted?.editor} />
        <Box sx={{ flexGrow: 1 }} />
        <DefinitionProblemsButton mounted={mounted} />
        <DefinitionPreviewToggle
          hidden={layout.previewHidden}
          onToggle={layout.togglePreview}
        />
        <DefinitionCheckChip
          check={check}
          errorLine={errorLine}
          onShowError={showError}
        />
      </Stack>
      <Box sx={definitionSplitGrid(layout)}>
        <DefinitionEditor
          height={definitionEditorHeight}
          kind={kind}
          onChange={(next) => {
            if (!handlers.current.readOnly)
              handlers.current.onChange(next ?? '');
          }}
          onMount={(mountedEditor, monaco) => {
            mountedEditor.addCommand(
              monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS,
              () => handlers.current.onSave(),
            );
            // The preview follows the cursor, but not back to what it just
            // revealed: that would undo the reveal and switch its tab.
            mountedEditor.onDidChangeCursorPosition(({ position, source }) => {
              if (source !== revealSelectionSource)
                setCursor(mountedEditor.getModel()?.getOffsetAt(position));
            });
            setMounted({ editor: mountedEditor, monaco });
          }}
          readOnly={readOnly}
          savedAttributeCodes={savedAttributeCodes}
          scopeAttributes={scopeAttributes}
          value={value}
        />
        {!layout.previewHidden && (
          <DefinitionSplitHandle
            editorShare={layout.editorShare}
            onCommit={layout.commitResize}
            onResize={layout.resize}
          />
        )}
        <DefinitionPreviewPanel
          check={check}
          cursor={cursor}
          errorAction={
            errorLine === undefined
              ? undefined
              : {
                  label: t('definitionEditor.check.goToLine', {
                    line: errorLine,
                  }),
                  onClick: showError,
                }
          }
          hidden={layout.previewHidden}
          reveal={reveal}
        >
          {preview}
        </DefinitionPreviewPanel>
      </Box>
    </Box>
  );
};
