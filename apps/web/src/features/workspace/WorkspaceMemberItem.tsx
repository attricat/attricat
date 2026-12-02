import { personName } from '../../components/personName';
import {
  Box,
  Button,
  Chip,
  ListItem,
  ListItemAvatar,
  ListItemText,
  Stack,
} from '@mui/material';
import { UserAvatar } from '../../components/UserAvatar';
import { UserProfileLink } from '../../components/UserProfileLink';
import { userAvatarSizes } from '../../components/userAvatars';
import { useTranslation } from 'react-i18next';
import { activeMemberState, ownerRoleCode } from './constants';
import type { WorkspaceMember } from './schemas';
import type { useMemberGrantLabel } from './useMemberGrantLabel';
import { Trash2Icon, ArrowRightLeftIcon, UnlinkIcon } from 'lucide-react';

/** One member with their roles and what the viewer may do to them. */
export const WorkspaceMemberItem = ({
  canGrantRoles,
  canManageSignIn,
  currentUserId,
  grantLabel,
  isOwner,
  member,
  onRevoke,
  onTransfer,
  onUnlink,
  revoking,
  transferring,
  unlinking,
}: {
  canGrantRoles: boolean;
  canManageSignIn: boolean;
  currentUserId: string | undefined;
  grantLabel: ReturnType<typeof useMemberGrantLabel>;
  /** The viewer owns the workspace. */
  isOwner: boolean | undefined;
  member: WorkspaceMember;
  onRevoke: (grantId: string, role: string) => void;
  onTransfer: () => void;
  onUnlink: () => void;
  revoking: boolean;
  transferring: boolean;
  unlinking: boolean;
}) => {
  const { t } = useTranslation();
  const name = personName(member.display_name, member.email);
  return (
    <ListItem divider>
      <ListItemAvatar>
        <UserAvatar
          avatarFileId={member.avatar_file_id}
          name={name}
          size={userAvatarSizes.list}
        />
      </ListItemAvatar>
      <ListItemText
        primary={
          <UserProfileLink userId={member.user_id}>{name}</UserProfileLink>
        }
        // The roles below need a block, not a paragraph.
        slotProps={{ secondary: { component: 'div' } }}
        secondary={
          <>
            {t('workspace.memberSummary', {
              email: member.email,
              state: t(`workspace.memberStates.${member.state}`),
            })}
            {member.grants.length > 0 && (
              <Box
                aria-label={t('workspace.memberRoles')}
                role="list"
                sx={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 1,
                  mt: 1,
                }}
              >
                {member.grants.map((grant) => {
                  const role = grantLabel(grant);
                  // Only an owner can change an owner's access.
                  const revocable =
                    canGrantRoles &&
                    (isOwner || grant.role_code !== ownerRoleCode);
                  const confirmRevoke = () => onRevoke(grant.id, role);
                  return (
                    <Box key={grant.id} role="listitem">
                      <Chip
                        label={role}
                        {...(revocable && {
                          'aria-label': t('workspace.revoke', {
                            role,
                          }),
                          deleteIcon: <Trash2Icon />,
                          disabled: revoking,
                          onClick: confirmRevoke,
                          onDelete: confirmRevoke,
                        })}
                      />
                    </Box>
                  );
                })}
              </Box>
            )}
          </>
        }
      />
      <Stack direction="row" sx={{ gap: 1 }}>
        {canManageSignIn && member.identity_linked && (
          <Button
            disabled={unlinking}
            onClick={onUnlink}
            startIcon={<UnlinkIcon />}
          >
            {t('workspace.unlinkIdentity')}
          </Button>
        )}
        {isOwner &&
          member.user_id !== currentUserId &&
          member.state === activeMemberState && (
            <Button
              disabled={transferring}
              onClick={onTransfer}
              startIcon={<ArrowRightLeftIcon />}
            >
              {t('workspace.transferOwnership')}
            </Button>
          )}
      </Stack>
    </ListItem>
  );
};
