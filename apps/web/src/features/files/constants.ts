export const fileStatuses = {
  uploading: 'uploading',
  /** Waiting for a malware scan; nothing can read or attach it yet. */
  scanning: 'scanning',
  queued: 'queued',
  processing: 'processing',
  ready: 'ready',
  failed: 'failed',
  /** Rejected by the malware scan; it is never served. */
  infected: 'infected',
  deleted: 'deleted',
} as const;

export const FILE_STATUS_VALUES = [
  fileStatuses.uploading,
  fileStatuses.scanning,
  fileStatuses.queued,
  fileStatuses.processing,
  fileStatuses.ready,
  fileStatuses.failed,
  fileStatuses.infected,
  fileStatuses.deleted,
] as const;

/** Statuses after which a file's thumbnail may still become available. */
export const THUMBNAIL_POLLING_STATUSES: ReadonlySet<string> = new Set([
  fileStatuses.uploading,
  fileStatuses.scanning,
  fileStatuses.queued,
  fileStatuses.processing,
]);

/** Statuses of a file that will never be served. */
export const UNAVAILABLE_FILE_STATUSES: ReadonlySet<string> = new Set([
  fileStatuses.failed,
  fileStatuses.infected,
  fileStatuses.deleted,
]);

export const THUMBNAIL_VARIANT_KIND = 'thumbnail';
export const DISPLAY_VARIANT_KIND = 'display';
/** The narrowest a gallery card gets: room for its actions and notes button. */
export const GALLERY_CARD_MIN_WIDTH = 200;
export const GALLERY_PAGE_SIZE = 24;
export const IMAGE_ZOOM_STEP = 0.5;
export const IMAGE_MIN_ZOOM = 1;
export const IMAGE_MAX_ZOOM = 4;
export const SUPPORTED_IMAGE_MIME_TYPES: ReadonlySet<string> = new Set([
  'image/png',
  'image/jpeg',
  'image/gif',
  'image/webp',
]);
export const THUMBNAIL_POLL_INTERVAL = 1_000;
export const MAX_THUMBNAIL_RETRIES = 3;
/** Query parameter that busts the browser cache when retrying a thumbnail. */
export const THUMBNAIL_RETRY_QUERY_PARAMETER = 'retry';
/** Upper bound on remembered loaded thumbnail sources. */
export const MAX_LOADED_THUMBNAIL_SOURCES = 256;
export const THUMBNAIL_SPINNER_SIZE = 20;
export const THUMBNAIL_FADE_IN_TRANSITION = 'opacity 200ms ease-in';

/** Thumbnail size for files listed in the attribute editor. */
export const UPLOADED_FILE_THUMBNAIL_SIZE = 48;

export const IMAGE_MIME_PREFIX = 'image/';
export const MIME_GROUP_WILDCARD_SUFFIX = '/*';

/** Multipart form fields used by upload endpoints. */
export const uploadFormFields = {
  contextId: 'context_id',
  file: 'file',
  files: 'files',
} as const;
/** The square variant the file worker produces for member avatars. */
export const AVATAR_VARIANT_KIND = 'avatar';

/** API error code for file IDs a write cannot reference or claim. */
export const invalidFileReferencesCode = 'invalid_file_references';
/** API error code for a file still waiting for its malware scan. */
export const fileScanPendingCode = 'file_scan_pending';
/** API error code for a file the malware scan rejected. */
export const fileInfectedCode = 'file_infected';
/** How often a save waiting for staged files' malware scans tries again. */
export const SCAN_WAIT_INTERVAL = 1_000;
/** How long a save waits for staged files' malware scans before failing. */
export const MAX_SCAN_WAIT = 120_000;
