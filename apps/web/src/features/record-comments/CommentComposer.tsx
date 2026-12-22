import { useForm, useStore } from '@tanstack/react-form';
import { useMutation } from '@tanstack/react-query';
import { Alert, Box, Button, Stack, Typography } from '@mui/material';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ApiRequestError } from '../../api/request';
import { draftEditors } from '../drafts/constants';
import { DraftRestoreDialog } from '../drafts/DraftRestoreDialog';
import { useEditorDraft } from '../drafts/useEditorDraft';
import { createComment, updateComment } from './api';
import { MarkdownContent } from '../markdown/MarkdownContent';
import { maxCommentLength, commentComposerMaxWidth } from './constants';
import { MentionTextField } from './MentionTextField';
import {
  commentDraftSchema,
  commentInputSchema,
  type RecordComment,
} from './schemas';
import { errorMessage } from '../../api/errors';
import { httpStatus } from '../../api/httpStatus';

/** Responses that mean the user can no longer comment on this record. */
const refusedStatuses: ReadonlySet<number> = new Set([
  httpStatus.unauthorized,
  httpStatus.forbidden,
  httpStatus.notFound,
]);

export const CommentComposer = ({
  recordId,
  comment,
  disabled = false,
  onSaved,
  onCancel,
  onReload,
}: {
  recordId: string;
  comment?: RecordComment;
  disabled?: boolean;
  onSaved: () => void;
  onCancel?: () => void;
  onReload?: () => Promise<void>;
}) => {
  const { t } = useTranslation();
  const inputId = useId();
  const [preview, setPreview] = useState(false);
  const mutation = useMutation({
    meta: { toast: false },
    mutationFn: async (body: string) => {
      if (comment)
        await updateComment(recordId, comment.id, comment.revision, body);
      else await createComment(recordId, body);
    },
    onSuccess: () => {
      draft.clear();
      onSaved();
    },
  });
  const forbidden =
    mutation.error instanceof ApiRequestError &&
    refusedStatuses.has(mutation.error.status);
  const conflict =
    mutation.error instanceof ApiRequestError &&
    mutation.error.status === httpStatus.conflict;
  const locked = disabled || mutation.isPending || forbidden || conflict;
  const form = useForm({
    defaultValues: { body: comment?.body ?? '' },
    onSubmit: ({ value }) => {
      if (!locked && commentInputSchema.safeParse(value).success)
        mutation.mutate(value.body);
    },
  });
  const value = useStore(form.store, (state) => state.values);
  const valid = commentInputSchema.safeParse(value).success;
  const draft = useEditorDraft({
    editor: draftEditors.recordComment,
    resource: [recordId, comment?.id ?? 'new'],
    source: comment ? String(comment.revision) : null,
    ready: true,
    dirty: value.body !== (comment?.body ?? ''),
    value,
    schema: commentDraftSchema,
  });
  return (
    <Box
      component="form"
      onSubmit={(event) => {
        event.preventDefault();
        void form.handleSubmit();
      }}
      sx={{ maxWidth: commentComposerMaxWidth }}
    >
      <Stack spacing={2}>
        <form.Field name="body">
          {(field) => (
            <MentionTextField
              id={inputId}
              label={t(comment ? 'comments.editComment' : 'comments.comment')}
              required
              minRows={3}
              fullWidth
              disabled={disabled || mutation.isPending || forbidden}
              value={field.state.value}
              onBlur={field.handleBlur}
              onValueChange={field.handleChange}
              error={field.state.meta.isTouched && !valid}
              helperText={
                field.state.meta.isTouched && !valid
                  ? t('comments.validation', { max: maxCommentLength })
                  : t('comments.markdownHint', {
                      count: [...value.body].length,
                      max: maxCommentLength,
                    })
              }
            />
          )}
        </form.Field>
        {preview && (
          <Box component="section" aria-label={t('comments.preview')}>
            <Typography variant="subtitle2" sx={{ mb: 1 }}>
              {t('comments.preview')}
            </Typography>
            <MarkdownContent value={value.body} />
          </Box>
        )}
        {mutation.error && (
          <Alert severity="error">
            {conflict ? t('comments.conflict') : errorMessage(mutation.error)}
          </Alert>
        )}
        {conflict && onReload && (
          <Button type="button" onClick={() => void onReload()}>
            {t('comments.reload')}
          </Button>
        )}
        <Stack direction="row" spacing={1}>
          <Button
            type="submit"
            variant="contained"
            // An edit that changes nothing has nothing to save.
            disabled={locked || !valid || value.body === comment?.body}
          >
            {t(comment ? 'comments.save' : 'comments.post')}
          </Button>
          <Button
            type="button"
            aria-pressed={preview}
            onClick={() => setPreview(!preview)}
          >
            {t('comments.preview')}
          </Button>
          {onCancel && (
            <Button
              type="button"
              disabled={mutation.isPending}
              onClick={() => {
                draft.clear();
                onCancel();
              }}
            >
              {t('common.cancel')}
            </Button>
          )}
        </Stack>
      </Stack>
      <DraftRestoreDialog
        draft={draft.pending}
        onDiscard={draft.discard}
        onRestore={() => {
          const restored = draft.restore();
          if (restored) form.setFieldValue('body', restored.body);
        }}
      />
    </Box>
  );
};
