import { Box, Tab, Tabs, TextField } from '@mui/material';
import { EyeIcon, SquareMIcon, type LucideIcon } from 'lucide-react';
import { useState } from 'react';
import { compactIconSize } from '../../components/iconSizes';
import { useTranslation } from 'react-i18next';
import { MarkdownContent } from './MarkdownContent';
import { FieldHint } from '../../components/FieldHint';
import { useTabAccessibility } from '../../components/useTabAccessibility';

/** Writing the Markdown source, then seeing it formatted. */
const markdownTabs: readonly { labelKey: string; icon: LucideIcon }[] = [
  { labelKey: 'markdown.write', icon: SquareMIcon },
  { labelKey: 'markdown.preview', icon: EyeIcon },
];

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
  const [tab, setTab] = useState(0);
  return (
    <Box sx={{ minWidth: 0 }}>
      <Tabs
        value={tab}
        onChange={(_, next: number) => setTab(next)}
        aria-label={label}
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
      <Box hidden={tab !== 0} {...tabId.panel(0)} sx={{ pt: 2 }}>
        <TextField
          fullWidth
          multiline
          minRows={6}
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
          onChange={(event) => {
            if (!disabled) onChange(event.target.value);
          }}
        />
      </Box>
      <Box hidden={tab !== 1} {...tabId.panel(1)} sx={{ pt: 2 }}>
        {tab === 1 && <MarkdownContent value={value || t('records.notSet')} />}
      </Box>
    </Box>
  );
};
