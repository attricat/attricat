import { personName } from '../../components/personName';
import { useQuery } from '@tanstack/react-query';
import {
  Alert,
  Box,
  Button,
  CircularProgress,
  Divider,
  Skeleton,
  Stack,
  Typography,
} from '@mui/material';
import { PencilIcon, Trash2Icon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { LanguageSwitcher } from '../../components/LanguageSwitcher';
import {
  ProfileIcon,
  LanguageIcon,
  NumberFormatIcon,
  PasswordIcon,
  TimeZoneIcon,
} from '../../components/systemIcons';
import { UserAvatar } from '../../components/UserAvatar';
import { fileStatuses, THUMBNAIL_POLLING_STATUSES } from '../files/constants';
import { AvatarControls } from './AvatarControls';
import { ChangeDisplayNameDialog } from './ChangeDisplayNameDialog';
import { ChangePasswordDialog } from './ChangePasswordDialog';
import { DeleteAccountDialog } from './DeleteAccountDialog';
import { ProfileSection } from './ProfileSection';
import { SingleSignOnSection } from './SingleSignOnSection';
import { TwoStepSection } from './TwoStepSection';
import { NumberFormatPreference } from './NumberFormatPreference';
import { TimeZonePreference } from './TimeZonePreference';
import {
  avatarPollMilliseconds,
  profileAvatarSize,
  profileSkeletonWidth,
  profileValueSkeletonWidth,
} from './constants';
import { capabilities } from '../auth/capabilities';
import { sessionOptions } from '../auth/queryOptions';
import { useCan } from '../auth/useCan';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { Detail, DetailList } from '../../components/DetailList';

const AccountDetail = ({
  label,
  value,
}: {
  label: string;
  value: ReactNode;
}) => (
  <Detail label={label} mono>
    {value ?? <Skeleton width={profileValueSkeletonWidth} />}
  </Detail>
);

export const ProfilePage = () => {
  const { t } = useTranslation();
  const session = useQuery({
    ...sessionOptions(),
    // Follow an uploaded avatar until the file worker has processed it.
    refetchInterval: (query) =>
      THUMBNAIL_POLLING_STATUSES.has(query.state.data?.avatar?.status ?? '')
        ? avatarPollMilliseconds
        : false,
  });
  const account = session.data;
  const name = personName(account?.display_name, account?.email);
  const [editingName, setEditingName] = useState(false);
  const [changingPassword, setChangingPassword] = useState(false);
  const [deletingAccount, setDeletingAccount] = useState(false);
  const canManageWorkspace = useCan(capabilities.workspaceManage);
  const [uploadProgress, setUploadProgress] = useState<number | null>(null);
  const avatar = account?.avatar;
  const avatarProcessing =
    uploadProgress !== null ||
    THUMBNAIL_POLLING_STATUSES.has(avatar?.status ?? '');
  return (
    <Stack spacing={6}>
      <ApiErrorAlert error={session.error} />
      <ProfileSection
        description={t('profile.accountDescription')}
        icon={ProfileIcon}
        title={t('profile.accountDetails')}
      >
        <Stack
          direction={{ xs: 'column', sm: 'row' }}
          spacing={4}
          sx={{ alignItems: { xs: 'flex-start', sm: 'center' } }}
        >
          <Stack
            direction="row"
            spacing={4}
            sx={{ alignItems: 'center', flex: 1, minWidth: 0, width: '100%' }}
          >
            <Box sx={{ flexShrink: 0, position: 'relative' }}>
              <UserAvatar
                avatarFileId={
                  avatar?.status === fileStatuses.ready ? avatar.file_id : null
                }
                name={name}
                size={profileAvatarSize}
              />
              {avatarProcessing && (
                <CircularProgress
                  aria-label={t('profile.avatarProcessing')}
                  size={profileAvatarSize}
                  sx={{ left: 0, position: 'absolute', top: 0 }}
                  thickness={2}
                  value={uploadProgress ?? undefined}
                  variant={
                    uploadProgress === null ? 'indeterminate' : 'determinate'
                  }
                />
              )}
            </Box>
            <Box sx={{ flex: 1, minWidth: 0 }}>
              <Typography component="p" noWrap variant="h4">
                {name ?? <Skeleton width={profileSkeletonWidth} />}
              </Typography>
              <Typography color="textSecondary" noWrap variant="body2">
                {account
                  ? account.display_name
                    ? account.email
                    : t('profile.displayNameNotSet')
                  : null}
              </Typography>
            </Box>
          </Stack>
          <Button
            disabled={!account}
            onClick={() => setEditingName(true)}
            startIcon={<PencilIcon />}
            variant="outlined"
          >
            {t('profile.changeDisplayName')}
          </Button>
        </Stack>
        {avatar?.status === fileStatuses.failed && (
          <Alert severity="error" sx={{ mt: 4 }}>
            {t('profile.avatarFailed')}
          </Alert>
        )}
        {avatar?.status === fileStatuses.infected && (
          <Alert severity="error" sx={{ mt: 4 }}>
            {t('apiErrors.file_infected')}
          </Alert>
        )}
        <Box sx={{ mt: 4 }}>
          <AvatarControls
            disabled={!account || avatarProcessing}
            hasAvatar={Boolean(avatar)}
            onProgress={setUploadProgress}
          />
        </Box>
        {editingName && account && (
          <ChangeDisplayNameDialog
            initialName={account.display_name ?? ''}
            onClose={() => setEditingName(false)}
          />
        )}
        <Divider sx={{ my: 5 }} />
        <DetailList>
          <AccountDetail label={t('profile.userId')} value={account?.user_id} />
          <AccountDetail
            label={t('profile.activeWorkspace')}
            value={account?.workspace_id}
          />
        </DetailList>
      </ProfileSection>
      {account?.password_change_available && (
        <ProfileSection
          description={t('profile.passwordDescription')}
          icon={PasswordIcon}
          title={t('profile.password')}
        >
          <Button
            onClick={() => setChangingPassword(true)}
            startIcon={<PencilIcon />}
            sx={{ alignSelf: 'flex-start' }}
            variant="outlined"
          >
            {t('profile.changePassword')}
          </Button>
          {changingPassword && (
            <ChangePasswordDialog
              email={account.email}
              onClose={() => setChangingPassword(false)}
            />
          )}
        </ProfileSection>
      )}
      <ProfileSection
        description={t('profile.languageDescription')}
        icon={LanguageIcon}
        title={t('language.label')}
      >
        <LanguageSwitcher />
      </ProfileSection>
      <ProfileSection
        description={t('timeZone.description')}
        icon={TimeZoneIcon}
        title={t('timeZone.label')}
      >
        <TimeZonePreference disabled={!account} />
      </ProfileSection>
      <ProfileSection
        description={t('numberFormat.description')}
        icon={NumberFormatIcon}
        title={t('numberFormat.label')}
      >
        <NumberFormatPreference disabled={!account} />
      </ProfileSection>
      {account && (
        <TwoStepSection passwordAvailable={account.password_change_available} />
      )}
      <SingleSignOnSection />
      <ProfileSection
        description={t('profile.deleteAccountDescription')}
        icon={Trash2Icon}
        title={t('profile.deleteAccount')}
      >
        <Button
          color="error"
          disabled={!account}
          onClick={() => setDeletingAccount(true)}
          startIcon={<Trash2Icon />}
          sx={{ alignSelf: 'flex-start' }}
          variant="outlined"
        >
          {t('profile.deleteAccount')}
        </Button>
        {deletingAccount && account && (
          <DeleteAccountDialog
            email={account.email}
            onClose={() => setDeletingAccount(false)}
            managedWorkspaceId={
              canManageWorkspace ? account.workspace_id : null
            }
            passwordAvailable={account.password_change_available}
          />
        )}
      </ProfileSection>
    </Stack>
  );
};
