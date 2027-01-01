import { publicationStatuses, publicationWithdrawnReasons } from './constants';
import type { RecordPublicationStatus } from './schemas';

/**
 * Whether a change to the record or its context, rather than a decision,
 * ended the approval. An exporter may still show the last approved version.
 */
export const approvalLapsed = (publication: RecordPublicationStatus) =>
  publication.status === publicationStatuses.notPublished &&
  (publication.withdrawn_reason === publicationWithdrawnReasons.recordChanged ||
    publication.withdrawn_reason ===
      publicationWithdrawnReasons.contextChanged);

/** Whether the record can be unpublished: approved, or its approval lapsed. */
export const canUnpublish = (publication: RecordPublicationStatus) =>
  publication.status === publicationStatuses.published ||
  approvalLapsed(publication);

/** The translation key naming the publication's status. */
export const publicationStatusLabelKey = (
  publication: RecordPublicationStatus,
) =>
  approvalLapsed(publication)
    ? ('records.publication.approvalLapsed' as const)
    : (`records.publication.${publication.status}` as const);
