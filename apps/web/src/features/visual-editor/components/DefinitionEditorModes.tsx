import { useState, type ComponentProps, type ReactNode } from 'react';
import {
  pathDefinition,
  type DefinitionTarget,
} from '../../definition-editor/definitionNavigation';
import { useDefinitionLayout } from '../../definition-editor/definitionLayout';
import { DefinitionWorkspace } from '../../definition-editor/DefinitionWorkspace';
import { editorModes, type EditorMode } from '../editorModes';
import { useEditorMode } from '../useEditorMode';
import { EditorModeSwitch } from './EditorModeSwitch';
import { ShowInYamlContext, type DefinitionPath } from './showInYamlContext';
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
  // Both editors share one layout, so hiding the preview carries over.
  const layout = useDefinitionLayout();
  // Where YAML opens when the visual editor asks to show a place there.
  const [target, setTarget] = useState<DefinitionTarget>();
  const changeMode = (next: EditorMode) => {
    setTarget(undefined);
    setMode(next);
  };
  const showInYaml = (path: DefinitionPath) => {
    setTarget(pathDefinition(yaml.value, path));
    setMode(editorModes.yaml);
  };
  const withSwitch = (
    <>
      <EditorModeSwitch mode={mode} onChange={changeMode} />
      {toolbar}
    </>
  );
  return mode === editorModes.visual ? (
    <ShowInYamlContext value={showInYaml}>
      {visual({
        check: yaml.check,
        layout,
        onSave: yaml.onSave,
        onShowYaml: () => changeMode(editorModes.yaml),
        preview: yaml.preview,
        toolbar: withSwitch,
      })}
    </ShowInYamlContext>
  ) : (
    <DefinitionWorkspace
      {...yaml}
      layout={layout}
      revealOnMount={target}
      toolbar={withSwitch}
    />
  );
};
