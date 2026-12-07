import type { ComponentProps, ReactNode } from 'react';
import { DefinitionWorkspace } from '../../definition-editor/DefinitionWorkspace';
import { editorModes } from '../editorModes';
import { useEditorMode } from '../useEditorMode';
import { EditorModeSwitch } from './EditorModeSwitch';
import type { VisualDefinitionWorkspace } from './VisualDefinitionWorkspace';

/** What a visual editor's workspace shares with the YAML editor's. */
export type VisualWorkspaceProps = Omit<
  ComponentProps<typeof VisualDefinitionWorkspace>,
  'children' | 'reveal'
>;

/**
 * A definition editor with a visual editor and YAML, and the switch
 * between them first in its toolbar.
 */
export const DefinitionEditorModes = ({
  toolbar,
  visual,
  ...yaml
}: ComponentProps<typeof DefinitionWorkspace> & {
  /** The visual editor in its workspace, given what it shares with YAML. */
  visual: (workspace: VisualWorkspaceProps) => ReactNode;
}) => {
  const [mode, setMode] = useEditorMode();
  const withSwitch = (
    <>
      <EditorModeSwitch mode={mode} onChange={setMode} />
      {toolbar}
    </>
  );
  return mode === editorModes.visual ? (
    visual({
      check: yaml.check,
      onSave: yaml.onSave,
      onShowYaml: () => setMode(editorModes.yaml),
      preview: yaml.preview,
      toolbar: withSwitch,
    })
  ) : (
    <DefinitionWorkspace {...yaml} toolbar={withSwitch} />
  );
};
