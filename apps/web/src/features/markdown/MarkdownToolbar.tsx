import { Box } from '@mui/material';
import {
  BoldIcon,
  CodeIcon,
  HeadingIcon,
  ItalicIcon,
  LinkIcon,
  ListIcon,
  ListOrderedIcon,
  TextQuoteIcon,
  type LucideIcon,
} from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../components/iconSizes';
import { LabeledIconButton } from '../../components/LabeledIconButton';
import { markdownFormats, type MarkdownFormat } from './markdownFormats';

const toolbarButtons: readonly {
  format: MarkdownFormat;
  labelKey: string;
  icon: LucideIcon;
}[] = [
  {
    format: markdownFormats.bold,
    labelKey: 'markdown.format.bold',
    icon: BoldIcon,
  },
  {
    format: markdownFormats.italic,
    labelKey: 'markdown.format.italic',
    icon: ItalicIcon,
  },
  {
    format: markdownFormats.heading,
    labelKey: 'markdown.format.heading',
    icon: HeadingIcon,
  },
  {
    format: markdownFormats.link,
    labelKey: 'markdown.format.link',
    icon: LinkIcon,
  },
  {
    format: markdownFormats.bulletList,
    labelKey: 'markdown.format.bulletList',
    icon: ListIcon,
  },
  {
    format: markdownFormats.orderedList,
    labelKey: 'markdown.format.orderedList',
    icon: ListOrderedIcon,
  },
  {
    format: markdownFormats.quote,
    labelKey: 'markdown.format.quote',
    icon: TextQuoteIcon,
  },
  {
    format: markdownFormats.code,
    labelKey: 'markdown.format.code',
    icon: CodeIcon,
  },
];

/** Formatting buttons for the Markdown source. */
export const MarkdownToolbar = ({
  disabled,
  onFormat,
}: {
  disabled: boolean;
  onFormat: (format: MarkdownFormat) => void;
}) => {
  const { t } = useTranslation();
  return (
    <Box
      role="toolbar"
      aria-label={t('markdown.formatting')}
      sx={{ display: 'flex', flexWrap: 'wrap' }}
    >
      {toolbarButtons.map(({ format, labelKey, icon: Icon }) => (
        <LabeledIconButton
          key={format}
          label={t(labelKey)}
          size="small"
          disabled={disabled}
          // Keeps focus and the selection in the text the button formats.
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onFormat(format)}
        >
          <Icon aria-hidden size={compactIconSize} />
        </LabeledIconButton>
      ))}
    </Box>
  );
};
