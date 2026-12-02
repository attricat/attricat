import { Trans, useTranslation } from 'react-i18next';
import { Timestamp } from '../../time/Timestamp';

/** When a listed conversation last changed. */
export const ConversationUpdatedAt = ({ value }: { value: string }) => {
  const { t } = useTranslation();
  return (
    <Trans
      components={{
        // The list item around it already takes focus.
        timestamp: <Timestamp focusable={false} value={value} />,
      }}
      i18nKey="agents.updatedAt"
      t={t}
    />
  );
};
