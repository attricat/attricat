# Files

Upload files to file attributes, download them, and hold them for retention.

Downloads return `409 file_processing` until the file is `ready`. With malware scanning enabled, a new file is `scanning` until its scan finds it clean, and `infected` if the scan rejects it.

## POST /records/{record_id}/file-attributes/{attribute_code}/uploads

Upload files to a record

Upload with `multipart/form-data`: one or more `files` parts and an optional `context_id` part.

## POST /blueprints/{blueprint_id}/file-attributes/{attribute_code}/staged-uploads

Upload files for a new record

Uploads files for a record you are about to create, with the same body as an upload to a record. Returns `files` and `expires_at`. Needs permission to create records. Pass the returned IDs in `files` of `POST /records`; files no record uses within an hour are deleted.

## PUT /records/{record_id}/file-attributes/{attribute_code}/references

Reorder or remove a file attribute's files

`{"context_id"?, "expected_file_ids", "file_ids"}`. `expected_file_ids` is the current list and `file_ids` the new one, taken from it. Returns `{"record_updated_at"}`, or `409 file_references_changed` if the list changed. Removed files stay in history.

## GET /files/{file_id}

Read a file's metadata

Metadata and processing status.

## GET /files/{file_id}/download

Download a file

The original file. Supports one `Range`.

## GET /files/{file_id}/variants/{kind}/download

Download a file variant

`kind` is `thumbnail` or `display`.

## GET /files/{file_id}/retention-holds

List a file's retention holds

## POST /files/{file_id}/retention-holds

Place a retention hold

Places an explicit hold with `{"days": 365, "reason": "…"}`. Needs `files.hold`.

## POST /files/{file_id}/retention-holds/{hold_id}/release

Release a retention hold

Releases an explicit hold early. Needs `files.hold`. Holds placed by a status cannot be released.
