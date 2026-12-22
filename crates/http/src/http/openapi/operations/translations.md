# Translations

The lexicon that translates blueprint labels. See [Translate labels](/builders/translations/).

## GET /lexicon/entries

List lexicon entries

Optionally for one `language`. Needs `records.read`.

## PUT /lexicon/entries

Create or replace a lexicon entry

Takes `key`, optional `context`, `language`, optional `plural_category` (default `other`), and `text`. Needs `blueprints.write`.

## DELETE /lexicon/entries

Delete a lexicon entry

Deletes the entry identified by the `key`, `context`, `language`, and `plural_category` query parameters. Needs `blueprints.write`.

## GET /lexicon/export

Export a language

Exports one `language` as an import file. Needs `blueprints.read`.

## POST /lexicon/import

Import a language file

Imports a file for one language; `mode=replace` also deletes entries missing from it. Needs `blueprints.write`.

## GET /lexicon/report

Report missing translations

Untranslated references, missing plural categories, and orphaned entries for comma-separated `languages`. Needs `blueprints.read`.
