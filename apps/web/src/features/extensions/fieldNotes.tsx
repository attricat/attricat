import { Chip, Fade, Popover, Stack, Tooltip, Typography } from '@mui/material';
import { EllipsisIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { LabeledIconButton } from '../../components/LabeledIconButton';
import {
  createContext,
  useContext,
  useMemo,
  useState,
  type MouseEvent,
  type ReactNode,
} from 'react';
import { compactIconSize, smallIconSize } from '../../components/iconSizes';

/** Keeps the notes button within the file name's line. */
const fileNotesButtonPadding = 0.25;
/** A note reads as a paragraph, not one long line. */
const fileNotesMaxWidth = 320;
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { offeredBadgeAction } from './actionAvailability';
import type { ActionTarget } from './actions';
import type { ExtensionContribution, ExtensionRuntimeScope } from './api';
import {
  defaultFieldNoteTone,
  extensionOutlets,
  type FieldNoteTone,
} from './constants';
import {
  actionStates,
  fieldNoteLookups,
  useRecordFieldNotes,
  type AttributeFieldNote,
  type FieldNoteBadge,
} from './fieldNotesData';
import { renderHostIcon } from './hostIcons';
import { useExtensionRuntime } from './useExtensionRuntime';
import { useInvokeExtensionAction } from './useInvokeExtensionAction';

type FieldNotes = {
  attribute: ReturnType<typeof fieldNoteLookups>['attribute'];
  file: ReturnType<typeof fieldNoteLookups>['file'];
  /** The badge-only action a badge names, when it is offered and enabled. */
  badgeAction: (
    extensionId: string,
    actionId: string | undefined,
  ) => ExtensionContribution | undefined;
  target: ActionTarget;
};

const FieldNotesContext = createContext<FieldNotes | null>(null);

/**
 * Asks every extension once for the record's field notes and offers them to
 * the fields and files below. Without a provider, fields show no notes.
 */
export const FieldNotesProvider = ({
  children,
  conditions,
  contextId,
  recordId,
  runtimeScope,
}: {
  children: ReactNode;
  /** What the page knows for badge actions' `when` conditions. */
  conditions: Pick<ActionTarget, 'blueprintCode' | 'canWrite' | 'recordTags'>;
  contextId: string | null;
  recordId: string;
  runtimeScope: ExtensionRuntimeScope;
}) => {
  const notes = useRecordFieldNotes(recordId, contextId);
  const runtime = useExtensionRuntime(runtimeScope);
  const canRunCommands = useCan(capabilities.recordsWrite);
  const { blueprintCode, canWrite, recordTags } = conditions;
  const { blueprintId, blueprintVersion } = runtimeScope;
  const value = useMemo<FieldNotes>(() => {
    const target: ActionTarget = {
      blueprintId,
      blueprintVersion,
      blueprintCode,
      canRunCommands,
      canWrite,
      contextId,
      recordIds: [recordId],
      recordTags,
    };
    const states = actionStates(notes.data, recordId);
    return {
      ...fieldNoteLookups(notes.data?.records[recordId] ?? []),
      badgeAction: (extensionId, actionId) =>
        offeredBadgeAction(runtime.data, extensionId, actionId, target, states),
      target,
    };
  }, [
    blueprintCode,
    blueprintId,
    blueprintVersion,
    canRunCommands,
    canWrite,
    contextId,
    notes.data,
    recordId,
    recordTags,
    runtime.data,
  ]);
  return <FieldNotesContext value={value}>{children}</FieldNotesContext>;
};

const chipColor = (tone: FieldNoteTone) =>
  tone === defaultFieldNoteTone ? 'default' : tone;

/**
 * A badge as a small chip whose tooltip also names its extension; a button
 * when it runs one of the extension's actions.
 */
export const NoteBadge = ({
  badge,
  extensionName,
  onClick,
}: {
  badge: FieldNoteBadge;
  extensionName: string;
  onClick?: (event: MouseEvent) => void;
}) => {
  const title = badge.tooltip
    ? `${badge.tooltip} · ${extensionName}`
    : extensionName;
  return (
    <Tooltip describeChild title={title}>
      <Chip
        color={chipColor(badge.tone)}
        icon={
          badge.icon ? renderHostIcon(badge.icon, compactIconSize) : undefined
        }
        label={badge.label}
        onClick={onClick}
        size="small"
        variant="outlined"
      />
    </Tooltip>
  );
};

const FieldBadge = ({
  attributeCode,
  entry,
  notes,
}: {
  attributeCode: string;
  entry: AttributeFieldNote & { badge: FieldNoteBadge };
  notes: FieldNotes;
}) => {
  const invoke = useInvokeExtensionAction();
  const action = notes.badgeAction(entry.extensionId, entry.badge.action);
  return (
    <NoteBadge
      badge={entry.badge}
      extensionName={entry.extensionName}
      onClick={
        action
          ? () =>
              void invoke(action, extensionOutlets.recordAttributeAction, {
                ...notes.target,
                attributeCode,
              })
          : undefined
      }
    />
  );
};

/**
 * The badges and notes extensions gave for one field, in one row below it.
 * Every field's notes arrive in the same response, so they appear together.
 */
export const FieldNotesRow = ({ attributeCode }: { attributeCode: string }) => {
  const notes = useContext(FieldNotesContext);
  const entries = notes?.attribute(attributeCode) ?? [];
  if (!notes || !entries.length) return null;
  return (
    <Fade appear in>
      <Stack
        direction="row"
        spacing={1}
        sx={{ alignItems: 'center', flexWrap: 'wrap' }}
        useFlexGap
      >
        {entries.map((entry) => [
          entry.badge && (
            <FieldBadge
              attributeCode={attributeCode}
              entry={{ ...entry, badge: entry.badge }}
              key={`${entry.extensionId}:badge`}
              notes={notes}
            />
          ),
          entry.note && (
            <Typography
              color="textSecondary"
              key={`${entry.extensionId}:note`}
              variant="caption"
            >
              {entry.note}
            </Typography>
          ),
        ])}
      </Stack>
    </Fade>
  );
};

/**
 * Notes extensions gave for one file, behind a button beside its name: a
 * note on every file of a gallery would crowd it.
 */
export const FileNotes = ({
  file,
}: {
  file: { id: string; filename: string };
}) => {
  const { t } = useTranslation();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const entries = useContext(FieldNotesContext)?.file(file.id) ?? [];
  if (!entries.length) return null;
  return (
    <Fade appear in>
      <span>
        <LabeledIconButton
          aria-expanded={Boolean(anchor)}
          aria-haspopup="dialog"
          label={t('extensions.fileNotes', { filename: file.filename })}
          onClick={(event) => setAnchor(event.currentTarget)}
          size="small"
          sx={{ p: fileNotesButtonPadding }}
        >
          <EllipsisIcon size={smallIconSize} />
        </LabeledIconButton>
        <Popover
          anchorEl={anchor}
          anchorOrigin={{ horizontal: 'right', vertical: 'bottom' }}
          onClose={() => setAnchor(null)}
          open={Boolean(anchor)}
          slotProps={{ paper: { sx: { maxWidth: fileNotesMaxWidth, p: 2 } } }}
          transformOrigin={{ horizontal: 'right', vertical: 'top' }}
        >
          <Stack spacing={1}>
            {entries.map((entry) => (
              <Typography key={entry.extensionId} variant="body2">
                {entry.note}
              </Typography>
            ))}
          </Stack>
        </Popover>
      </span>
    </Fade>
  );
};
