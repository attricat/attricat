# Attricat workspace export

This archive holds everything the workspace **{{workspace_name}}** stored in
Attricat when it was exported on {{exported_at}} (export `{{export_id}}`).
`manifest.json` says what is in it, how many of each, and anything that could
not be included.

Every file is plain text in an open format, apart from the stored files
themselves, which are the originals as they were uploaded.

## Layout

| Path | Contents |
| --- | --- |
| `manifest.json` | Format version, workspace, counts, record files per blueprint, files that were missing. |
| `workspace/contexts.jsonl` | Contexts (markets, languages, channels): `id`, `code`, `parent_id`, `data`. |
| `workspace/publication_channels.jsonl` | Contexts used as publication channels and their publication requirements. |
| `workspace/members.jsonl` | Members: user ID, email, display name, state and role grants. |
| `workspace/roles.jsonl` | Built-in and custom roles with their permissions. |
| `workspace/teams.jsonl` | Teams and the user IDs of their members. |
| `workspace/lexicon.jsonl` | Translations of labels. |
| `workspace/saved_views.jsonl` | Saved Explorer views, with their owner and visibility. |
| `workspace/rules.jsonl`, `workspace/workflows.jsonl` | Every version of each rule and workflow, with its YAML definition. |
| `blueprints/revisions.jsonl` | Every revision of every blueprint: status, dates, and the path of its definition. |
| `blueprints/<code>/<version>.yaml` | The YAML definition of each revision, as written. |
| `reusable_attributes/revisions.jsonl` | Every revision of every reusable attribute, with its YAML definition. |
| `reusable_attributes/groups.jsonl` | Groups of reusable attributes. |
| `records/<code>.jsonl` | The records of each blueprint, one JSON object per line (see below). Very large blueprints continue in `records/<code>-2.jsonl` and so on; `manifest.json` lists every file. |
| `records/comments.jsonl` | Comments on records. |
| `records/publications.jsonl` | Which records are published to which channel, when and by whom. |
| `history/values.jsonl` | Earlier values of record attributes, kept for the workspace's history period. |
| `history/status_transitions.jsonl` | Status changes of records. |
| `csv/<code>/<code>-0001.csv` | The records of each blueprint in the CSV format Attricat imports, in files of at most {{csv_rows}} records. |
| `files.jsonl` | Every stored file: ID, path in this archive, name, media type, size and SHA-256 digest. |
| `files/<file id>/<name>` | The stored files. |

`.jsonl` files are [JSON Lines](https://jsonlines.org): one UTF-8 JSON object
per line. Times are ISO 8601 in UTC. IDs are UUIDs and are the same
everywhere in the archive, so a comment's `record_id` is the `id` of a line in
a `records/*.jsonl` file, and a member's `user_id` is what `author_user_id`,
`owner_user_id` and similar fields name.

## Records

Each line of `records/<code>.jsonl` is one record:

```json
{
  "id": "0d5c…",
  "blueprint": "product",
  "blueprint_id": "7a1e…",
  "blueprint_version": 3,
  "created_at": "2026-05-04T09:12:44.120Z",
  "updated_at": "2026-11-30T16:02:10.004Z",
  "tags": ["imported"],
  "values": {
    "title": {"default": "Desk lamp", "de": "Schreibtischlampe"},
    "price": {"default": "49.90"},
    "supplier": {"default": ["a3f0…"]},
    "photos": {"default": [{"id": "5b2c…", "path": "files/5b2c…/lamp.jpg", "name": "lamp.jpg", "media_type": "image/jpeg", "sha256": "9f86…"}]}
  },
  "record_attributes": []
}
```

- `values` holds every attribute that has a value, keyed by attribute code,
  then by the code of the context the value was set in (`default` is the
  workspace's default context). Values inherited from a parent context are
  not repeated.
- Numbers are decimal strings so that no digits are lost.
- Relationships are lists of the IDs of the records they point to.
- Files are lists of objects whose `path` is the file's place in this
  archive. A file that is still being checked for malware, was found
  infected or was deleted is not included; its `path` is `null`. A file
  whose content could not be read from storage is listed under
  `missing_files` in `manifest.json`, and its path holds nothing or only the
  part that could be read.
- `record_attributes` lists the codes of reusable attributes added to that
  record rather than to its blueprint.
- `blueprint_version` is the revision the record follows; its definition is
  `blueprints/<code>/<version>.yaml`.

## Bringing the data back into Attricat

1. Create the contexts in `workspace/contexts.jsonl`.
2. Publish each blueprint from the YAML of its latest revision in
   `blueprints/`, targets of relationships first.
3. Import `csv/<code>/*.csv` for each blueprint on the Explorer's **Import**
   page, targets of relationships first. The CSV files name relationship
   targets by their key or label, as the import expects.

The CSV files carry the current values of attributes the latest blueprint
revision defines. Files, comments, history, publication state, saved views and
record IDs are not imported this way; they are in the other files for
reference and for other systems.

## Consistency

The export reads the workspace in many short steps. If people kept working
while it ran, a change made during the export may or may not be included.
`manifest.json` says whether the workspace was suspended, and so unchanged,
for the whole export.
