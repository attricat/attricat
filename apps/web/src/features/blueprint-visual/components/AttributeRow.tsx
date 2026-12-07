import { useSortable } from '@dnd-kit/react/sortable';
import {
  Box,
  Checkbox,
  Chip,
  Collapse,
  FormControlLabel,
  IconButton,
  Menu,
  Stack,
  Tooltip,
  Typography,
} from '@mui/material';
import {
  ArrowDownIcon,
  ArrowUpIcon,
  ChevronDownIcon,
  ChevronUpIcon,
  EllipsisIcon,
  GripVerticalIcon,
  Trash2Icon,
} from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { ActionMenuItem } from '../../../components/ActionMenuItem';
import { compactIconSize } from '../../../components/iconSizes';
import { attributeLabel } from '../../records/recordDisplay';
import type { VisualAttribute } from '../blueprintModel';
import { fieldKindIcons, fieldKindLabelKey } from '../fieldKindIcons';

/** Marks a row with its attribute's code, so it can be scrolled to. */
export const attributeRowAttribute = 'data-attribute-code';

/**
 * One attribute in the visual editor's list: its label, kind and whether it
 * is required, with its settings below when expanded.
 */
export const AttributeRow = ({
  attribute,
  children,
  count,
  disabled,
  expanded,
  id,
  isNew,
  onMove,
  onRemove,
  onRequiredChange,
  onToggle,
  requiredEditable,
}: {
  attribute: VisualAttribute;
  /** Its settings, shown when expanded. */
  children: ReactNode;
  count: number;
  disabled: boolean;
  expanded: boolean;
  /** A stable identity for dragging. */
  id: string;
  /** Whether it is not in the revision being revised. */
  isNew: boolean;
  onMove: (to: number) => void;
  onRemove: () => void;
  onRequiredChange: (required: boolean) => void;
  onToggle: () => void;
  /** Whether the record schema can say that it is required. */
  requiredEditable: boolean;
}) => {
  const { t } = useTranslation();
  const { handleRef, isDragSource, ref } = useSortable({
    disabled,
    id,
    index: attribute.index,
  });
  const [menuAnchor, setMenuAnchor] = useState<HTMLElement | null>(null);
  const label = attributeLabel(attribute);
  const Icon = fieldKindIcons[attribute.kind];
  const settingsId = `${id}-settings`;
  const closeMenu = () => setMenuAnchor(null);

  return (
    <Box
      component="li"
      ref={ref}
      {...{ [attributeRowAttribute]: attribute.code }}
      sx={{
        bgcolor: 'background.paper',
        border: 1,
        borderColor: 'divider',
        borderRadius: 1,
        boxShadow: isDragSource ? 3 : 0,
        // Shadows barely show on dark paper, so outline the lifted row too.
        outline: (theme) =>
          isDragSource ? `1px solid ${theme.palette.divider}` : 'none',
        listStyle: 'none',
        position: 'relative',
        zIndex: isDragSource ? 1 : undefined,
      }}
    >
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', minHeight: 56, pl: 0.5, pr: 1 }}
      >
        <IconButton
          aria-label={t('blueprintVisual.attributes.drag', {
            attribute: label,
          })}
          disabled={disabled}
          ref={handleRef}
          size="small"
          sx={{
            cursor: isDragSource ? 'grabbing' : 'grab',
            touchAction: 'none',
          }}
        >
          <GripVerticalIcon aria-hidden size={compactIconSize} />
        </IconButton>
        <Tooltip title={t(fieldKindLabelKey(attribute.kind))}>
          <Box
            component="span"
            sx={{ color: 'text.secondary', display: 'inline-flex' }}
          >
            <Icon
              aria-label={t(fieldKindLabelKey(attribute.kind))}
              role="img"
              size={compactIconSize}
            />
          </Box>
        </Tooltip>
        <Box
          component="button"
          type="button"
          aria-controls={settingsId}
          aria-expanded={expanded}
          onClick={onToggle}
          sx={{
            all: 'unset',
            cursor: 'pointer',
            flexGrow: 1,
            minWidth: 0,
            py: 1,
            '&:focus-visible': {
              outline: (theme) => `2px solid ${theme.palette.primary.main}`,
              outlineOffset: 2,
            },
          }}
        >
          <Typography noWrap sx={{ fontWeight: 'fontWeightBold' }}>
            {label}
          </Typography>
          <Typography color="textSecondary" noWrap variant="caption">
            {t(fieldKindLabelKey(attribute.kind))} · {attribute.code}
          </Typography>
        </Box>
        {isNew && (
          <Chip
            color="info"
            label={t('blueprintVisual.attributes.new')}
            size="small"
            variant="outlined"
          />
        )}
        {requiredEditable && (
          <FormControlLabel
            control={
              <Checkbox
                checked={attribute.required}
                disabled={disabled}
                onChange={(event) => onRequiredChange(event.target.checked)}
                size="small"
              />
            }
            label={t('blueprintVisual.attributes.required')}
            sx={{ mr: 0 }}
          />
        )}
        <Tooltip
          title={
            expanded
              ? t('blueprintVisual.attributes.hideSettings', {
                  attribute: label,
                })
              : t('blueprintVisual.attributes.showSettings', {
                  attribute: label,
                })
          }
        >
          <IconButton
            aria-controls={settingsId}
            aria-expanded={expanded}
            aria-label={t('blueprintVisual.attributes.settings', {
              attribute: label,
            })}
            onClick={onToggle}
            size="small"
          >
            {expanded ? (
              <ChevronUpIcon aria-hidden size={compactIconSize} />
            ) : (
              <ChevronDownIcon aria-hidden size={compactIconSize} />
            )}
          </IconButton>
        </Tooltip>
        <Tooltip
          title={t('blueprintVisual.attributes.actions', { attribute: label })}
        >
          <IconButton
            aria-haspopup="menu"
            aria-label={t('blueprintVisual.attributes.actions', {
              attribute: label,
            })}
            disabled={disabled}
            onClick={(event) => setMenuAnchor(event.currentTarget)}
            size="small"
          >
            <EllipsisIcon aria-hidden size={compactIconSize} />
          </IconButton>
        </Tooltip>
        <Menu
          anchorEl={menuAnchor}
          onClose={closeMenu}
          open={Boolean(menuAnchor)}
        >
          <ActionMenuItem
            disabled={attribute.index === 0}
            icon={ArrowUpIcon}
            onClick={() => {
              closeMenu();
              onMove(attribute.index - 1);
            }}
          >
            {t('blueprintVisual.attributes.moveUp')}
          </ActionMenuItem>
          <ActionMenuItem
            disabled={attribute.index === count - 1}
            icon={ArrowDownIcon}
            onClick={() => {
              closeMenu();
              onMove(attribute.index + 1);
            }}
          >
            {t('blueprintVisual.attributes.moveDown')}
          </ActionMenuItem>
          <ActionMenuItem
            icon={Trash2Icon}
            onClick={() => {
              closeMenu();
              onRemove();
            }}
            tone="destructive"
          >
            {t('blueprintVisual.attributes.remove')}
          </ActionMenuItem>
        </Menu>
      </Stack>
      <Collapse in={expanded} unmountOnExit>
        <Box
          id={settingsId}
          sx={{ borderColor: 'divider', borderTop: 1, p: 2 }}
        >
          {children}
        </Box>
      </Collapse>
    </Box>
  );
};
