import { Button, Tooltip } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { RouterButton } from '../../components/RouterLink';
import { compactIconSize } from '../../components/iconSizes';
import { CommentIcon } from '../../components/systemIcons';
import { commentsSectionId } from './constants';
import { useRecordCommentCount } from './useRecordCommentCount';

type Props = {
  recordId: string;
  /** Shows the comments where they are, instead of on the record page. */
  onOpen?: () => void;
};

/** Comment count leading to the record's comments; the label is in its tooltip. */
export const RecordCommentsLink = ({ recordId, onOpen }: Props) => {
  const { t } = useTranslation();
  const count = useRecordCommentCount(recordId).data;
  if (count === undefined) return null;
  const label = t('comments.count', { count });
  const icon = <CommentIcon size={compactIconSize} />;
  return (
    <Tooltip title={label}>
      {onOpen ? (
        <Button
          aria-label={label}
          onClick={onOpen}
          size="small"
          startIcon={icon}
          variant="text"
        >
          {count}
        </Button>
      ) : (
        <RouterButton
          aria-label={label}
          hash={commentsSectionId}
          params={{ recordId }}
          size="small"
          startIcon={icon}
          to="/records/$recordId"
          variant="text"
        >
          {count}
        </RouterButton>
      )}
    </Tooltip>
  );
};
