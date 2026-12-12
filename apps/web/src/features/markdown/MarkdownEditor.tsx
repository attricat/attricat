import { Box, Tab, Tabs, TextField } from '@mui/material';
import type { InputBaseComponentProps } from '@mui/material/InputBase';
import TextareaAutosize from '@mui/material/TextareaAutosize';
import { EyeIcon, SquareMIcon, type LucideIcon } from 'lucide-react';
import {
  useId,
  useImperativeHandle,
  useRef,
  useState,
  type FocusEventHandler,
  type Ref,
} from 'react';
import { compactIconSize } from '../../components/iconSizes';
import { useTranslation } from 'react-i18next';
import { MarkdownContent } from './MarkdownContent';
import { FieldHint } from '../../components/FieldHint';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import { markdownEditorMinRows, type MarkdownFormat } from './markdownFormats';
import type {
  MarkdownSourceEditor,
  MarkdownSourceHandle,
} from './MarkdownSourceEditor';
import { useMarkdownSourceEditor } from './markdownSourceEditorLoader';
import { MarkdownToolbar } from './MarkdownToolbar';

/** Writing the Markdown source, then seeing it formatted. */
const markdownTabs: readonly { labelKey: string; icon: LucideIcon }[] = [
  { labelKey: 'markdown.write', icon: SquareMIcon },
  { labelKey: 'markdown.preview', icon: EyeIcon },
];

type MarkdownInputProps = InputBaseComponentProps & {
  ref?: Ref<{ focus: () => void; value: string }>;
  value: string;
  labelId: string;
  SourceEditor: typeof MarkdownSourceEditor | undefined;
  source: Ref<MarkdownSourceHandle>;
  onSourceChange: (value: string) => void;
  onSourceReady: () => void;
};

/**
 * The text field's input: a textarea until the source editor has loaded, so
 * the field is there to type in at once, then the source editor, which takes
 * over the textarea's focus and selection before the textarea goes.
 */
const MarkdownInput = (props: InputBaseComponentProps) => {
  // The text field passes its `htmlInput` properties through untyped.
  const {
    ref,
    labelId,
    SourceEditor,
    source,
    onSourceChange,
    onSourceReady,
    ...input
  } = props as MarkdownInputProps;
  const textarea = useRef<HTMLTextAreaElement>(null);
  const editor = useRef<MarkdownSourceHandle>(null);
  // Only a field that started as a textarea has one to take over from.
  const [fallback, setFallback] = useState(!SourceEditor);
  const { value } = input;
  useImperativeHandle(
    ref,
    () => ({
      focus: () => (editor.current ?? textarea.current)?.focus(),
      value,
    }),
    [value],
  );
  useImperativeHandle(source, () => ({
    focus: () => editor.current?.focus(),
    format: (format) => editor.current?.format(format),
  }));
  return (
    <>
      {fallback && (
        <TextareaAutosize
          {...input}
          ref={textarea}
          minRows={markdownEditorMinRows}
        />
      )}
      {SourceEditor && (
        <SourceEditor
          ref={editor}
          className={input.className}
          value={value}
          disabled={Boolean(input.disabled)}
          labelId={labelId}
          describedBy={input['aria-describedby']}
          invalid={Boolean(input['aria-invalid'])}
          required={Boolean(input.required)}
          onFocus={input.onFocus as FocusEventHandler<HTMLElement> | undefined}
          onBlur={input.onBlur as FocusEventHandler<HTMLElement> | undefined}
          onChange={onSourceChange}
          takeOver={textarea}
          onReady={() => {
            setFallback(false);
            onSourceReady();
          }}
        />
      )}
    </>
  );
};

export const MarkdownEditor = ({
  label,
  value,
  onChange,
  disabled,
  required,
  error,
  helperText,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  disabled: boolean;
  required?: boolean;
  error?: string;
  helperText?: string;
}) => {
  const { t } = useTranslation();
  const tabId = useTabAccessibility();
  const fieldId = useId();
  const [tab, setTab] = useState(0);
  const SourceEditor = useMarkdownSourceEditor();
  const source = useRef<MarkdownSourceHandle>(null);
  const [sourceReady, setSourceReady] = useState(false);
  const change = (next: string) => {
    if (!disabled) onChange(next);
  };
  return (
    <Box sx={{ minWidth: 0 }}>
      {/* One rule under the tabs and the toolbar, in place of the tabs' own. */}
      <Box
        sx={{
          alignItems: 'center',
          borderBottom: 1,
          borderColor: 'divider',
          columnGap: 2,
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'space-between',
        }}
      >
        <Tabs
          value={tab}
          onChange={(_, next: number) => setTab(next)}
          aria-label={label}
          sx={{ borderBottom: 0, flexGrow: 1 }}
        >
          {markdownTabs.map(({ labelKey, icon: Icon }, index) => (
            <Tab
              icon={<Icon aria-hidden size={compactIconSize} />}
              key={labelKey}
              label={t(labelKey)}
              {...tabId.tab(index)}
            />
          ))}
        </Tabs>
        <MarkdownToolbar
          disabled={disabled || !sourceReady || tab !== 0}
          onFormat={(format: MarkdownFormat) => source.current?.format(format)}
        />
      </Box>
      <Box hidden={tab !== 0} {...tabId.panel(0)} sx={{ pt: 2 }}>
        <TextField
          fullWidth
          multiline
          id={fieldId}
          label={label}
          value={value}
          disabled={disabled}
          required={required}
          error={Boolean(error)}
          helperText={
            error ?? (
              // Spans: helper text renders inside a paragraph.
              <Box
                component="span"
                sx={{ display: 'flex', flexDirection: 'column', gap: 0.5 }}
              >
                {helperText && <FieldHint>{helperText}</FieldHint>}
                <FieldHint icon={SquareMIcon}>
                  {t('markdown.supported')}
                </FieldHint>
              </Box>
            )
          }
          onChange={(event) => change(event.target.value)}
          slotProps={{
            input: { inputComponent: MarkdownInput },
            htmlInput: {
              // The label's id, as TextField derives it from the field's.
              labelId: `${fieldId}-label`,
              SourceEditor,
              source,
              onSourceChange: change,
              onSourceReady: () => setSourceReady(true),
            },
          }}
        />
      </Box>
      <Box hidden={tab !== 1} {...tabId.panel(1)} sx={{ pt: 2 }}>
        {tab === 1 && <MarkdownContent value={value || t('records.notSet')} />}
      </Box>
    </Box>
  );
};
