---
title: Revisions and migration
description: How blueprint revisions work, why records stay pinned to one, and how to move them to a newer revision.
---

## Drafts, published revisions, and pinning

Each blueprint has a sequence of revisions: 1, 2, 3, and so on.

- A **draft** revision is saved but not in use. No record can use it. Saving your changes again makes a new draft revision. A saved draft can't be changed or deleted; one you don't publish stays unpublished.
- A **published** revision is frozen. Its YAML, attributes, views, and schemas never change again.
- The **current** revision is the highest published one. New records use it.

Every record is pinned to the revision it was created with, or last migrated to. Its values are validated by that revision's rules and shown with that revision's layout. Publishing revision 3 changes nothing for a record on revision 2 until someone migrates it.

As a result, a value keeps the meaning it had when it was written, even after the definition moves on.

## Create a new revision

In the web app, open the blueprint under **Manage → Blueprints** and create a new revision from the current one. With the CLI:

```sh
acli blueprint create-version <blueprint-id> --file product-v2.yaml
acli blueprint publish <blueprint-id> 2
```

The `code` must stay the same, and so must the `reset` of a generated attribute. Everything else can change.

## Outdated records

Once a newer revision is published, records on older revisions are **outdated**. You can find them in several places:

- The Explorer defaults to the current revision and shows a notice with a link to hidden older records.
- Selecting **All versions** in the Explorer and sorting by the **Schema** column puts the oldest revisions first.
- The record page marks an outdated record and links to its upgrade page.
- **Manage → Data health** counts outdated records per blueprint.

## Migrate one record

Open the record and choose to upgrade it. Attricat compares its current values with the target revision and reports one of these outcomes:

| Outcome | Meaning | What to do |
| --- | --- | --- |
| `ready` | Every value fits the new revision. | Migrate. |
| `needs_input` | The record's values don't fit the new revision: a newly required attribute has no value, or relationships exceed a new cardinality. | Fill in or correct the values on the upgrade page, then migrate. |

The target is always the current published revision. Migration copies values into the new revision, validates them, rebuilds the record's search data, and records the migration in one step. If anything fails, nothing changes.

With the CLI:

```sh
acli record migrate <record-id>
```

## Migrate many records

### From the web app

When existing records can follow a new revision without anyone entering data, the blueprint page offers **Migrate compatible records**. That holds when the revision only changes what records accept in ways every stored value still fits: it adds optional attributes, removes attributes, drops requirements, raises limits, adds allowed values, file types or relationship targets, or allows more links or files. Changes that only affect labels, views, defaults for new records, read-only display or locking (`readonly`, `lock_when_referenced`) never prevent it. When the revision narrows what records accept, for example by adding a requirement, lowering a limit, changing a value type, or adding a hierarchy, the page lists each reason instead. It starts a background batch that looks at every record pinned to any older revision of the blueprint. Starting it archives the values of removed attributes; they stay in value history. Each record whose migration is `ready` is migrated. The rest are left for review.

When you publish such a revision on the blueprint page and records remain on older ones, Attricat asks right away whether to migrate them. Choose **Start migration** to start the same batch, or **Not now** to leave the records as they are; **Migrate compatible records** stays available.

The blueprint's **Migrations** tab lists every batch with its target revision, progress, and counts of migrated, needs-review, and failed records. While a batch for the current revision is queued or running, the action is disabled.

| Batch status | Meaning |
| --- | --- |
| `queued` | Waiting for a worker. |
| `running` | Being processed. |
| `completed` | Every eligible record was examined. Some may still need review. |
| `failed` | Stopped after repeated errors. Records it already migrated stay migrated. |
| `superseded` | Replaced by a newer batch. |

Two server settings tune batches: `BLUEPRINT_MIGRATION_PAGE_SIZE` and `BLUEPRINT_MIGRATION_CONCURRENCY`. See the [configuration reference](/reference/configuration/#attricat-behavior-and-limits).

### From the CLI

`record migrate-bulk` migrates every `ready` record from one source revision and reports the rest:

```sh
acli record migrate-bulk --blueprint product --from-version 1 --dry-run
acli record migrate-bulk --blueprint product --from-version 1
```

The summary groups records into `ready`, `needs_input`, and `failed`. Records that need input are skipped; resolve them on their upgrade pages, then run the command again.

## Archive a blueprint

Archive a record blueprint you no longer want people to use. On the blueprint's page, choose **Archive**; it needs `blueprints.publish`. An archived blueprint:

- is not offered for new records, in the Explorer's blueprint list, as a navigation shortcut, as a relationship or link target, or when creating a rule;
- refuses new records with `blueprint_archived`, including those created by agents, extensions, and solution-pack sample data;
- keeps its existing records readable and editable, along with their history, publications, and migrations.

You cannot archive a blueprint while the latest published revision of another blueprint relates to it or owns its records; the error names those blueprints. Archive them first, or publish revisions that no longer refer to it. A new revision cannot refer to an archived blueprint either.

**Show archived** on the Blueprints page lists archived blueprints. Open one and choose **Restore** to offer it again. From the CLI, use `acli blueprint archive <blueprint-id>` and `acli blueprint restore <blueprint-id>`. Restore a blueprint before applying a solution pack whose sample data creates its records.

## Designing revisions that migrate cleanly

- **Add, don't change.** A new optional attribute keeps every record `ready`.
- **Don't reuse codes.** If `weight` changes from grams to kilograms, add `weight_kg` and retire `weight`. Reusing the code makes old values look valid and wrong.
- **Loosen before you tighten.** Publish a revision that adds a field, fill it in across the catalog, then publish a revision that makes it required.
- **Watch cardinality.** Changing a relationship from `many` to `one` blocks every record that has more than one target.
- **Bump includes on purpose.** A new mixin revision only reaches a blueprint when you publish a blueprint revision that points at it.
