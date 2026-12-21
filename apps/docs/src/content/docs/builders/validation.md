---
title: Validation
description: Constrain single values and whole records with JSON Schema, and understand how validation interacts with contexts.
---

Attricat validates every write on the server before anything is saved. Validation comes from these places:

1. **The attribute type.** A `number` attribute rejects `"abc"`; a `date` rejects `2026-13-01`.
2. **`value_schema`** on an attribute: a JSON Schema for one value.
3. **`record_schema`** on a blueprint: a JSON Schema for the whole record.
4. **`unique_keys`** on a blueprint: business identifiers no two records may share. See [Unique keys](#unique-keys).
5. **Checks** in the record schema's `x-attricat-checks`: comparisons between attributes and checks on linked records.
6. **Conditions** on status transitions, and **enforcing rules**.

Both schemas use JSON Schema Draft 2020-12. The web app uses the same schemas to warn you while you type, but the server's answer is the one that counts.

## Constrain one value

Write the schema as JSON inside a YAML string. Single quotes avoid escaping; for a longer schema, use a `|` block and indent the JSON under the key.

```yaml
attributes:
  - code: price
    value_type: number
    value_schema: '{"type":"number","minimum":0}'

  - code: sku
    value_type: string
    value_schema: '{"type":"string","pattern":"^[A-Z]{3}-[0-9]{4}$"}'

  - code: size
    value_type: string
    value_schema: '{"enum":["XS","S","M","L","XL"]}'
```

`value_schema` works on scalar attributes: strings, numbers, integers, booleans, dates, datetimes, times, and JSON values. Relationships and files cannot have one. Constrain relationships with `record_schema`.

A value that fails returns `422 attribute_value_schema_mismatch`.

### What forms show

Record forms describe a field's limits under it, after its description: text length (`minLength`, `maxLength`), number bounds (`minimum`, `maximum`, `exclusiveMinimum`, `exclusiveMaximum`), steps (`multipleOf`), and the `email` and `uri` formats. When a value breaks a rule, the error names that rule, such as "Enter at least 3 characters." Other keywords are still enforced; a value that fails one of them gets a general message.

A `pattern` is never shown as a regular expression. To tell people what it expects, add an optional `x-attricat-pattern-hint` beside it:

```yaml
attributes:
  - code: sku
    value_type: string
    value_schema: |-
      {
        "type": "string",
        "pattern": "^[A-Z]{3}-[0-9]{4}$",
        "x-attricat-pattern-hint": "Three capital letters, a hyphen and four digits, such as ABC-1234"
      }
```

The hint is shown under the field and in the error for a value that does not match. It needs a `pattern` in the same schema, is 1 to 200 characters, and can be [translated](/builders/translations/).

### Choice lists

A `string` attribute whose `value_schema` has an `enum` is edited by choosing one of its values: radio buttons for up to five values, and a list you can search for more. The Explorer filters it by choosing one value, or by whether it is set. To show something friendlier than the stored value, add an optional `x-attricat-enum-labels` map:

```yaml
attributes:
  - code: size
    value_type: string
    value_schema: |-
      {
        "enum": ["s", "m", "l"],
        "x-attricat-enum-labels": { "s": "Small", "m": "Medium", "l": "{{Large}}" }
      }
```

- Label some values or all of them. A value without a label shows as itself.
- Every labelled value must be in the `enum`. Labels are 1 to 200 characters and can be [translated](/builders/translations/#status-and-choice-labels).
- The choice field, record pages, Explorer table, filter values, and filter pills show the label. Searches, saved searches, the API, and exports use the stored value, so relabelling never changes data.
- A value that is no longer in the `enum` stays visible and is flagged, so you can choose a new one.

If the values are stages a record moves through, use a [status](#statuses) instead: it adds transitions and record controls.

Use `color` for blueprint tiles, choices and statuses. To color choices, replace the labels map with an options list inside `value_schema`:

```json
{
  "type": "string",
  "enum": ["s", "m", "l"],
  "x-attricat-enum-options": [
    { "code": "s", "label": "Small", "color": "teal" },
    { "code": "m", "label": "Medium", "color": "blue" },
    { "code": "l", "label": "{{Large}}", "color": "purple" }
  ]
}
```

The visual editor offers the same **Color** selector for each. Choose **Default** to clear an override. Changing colors alone does not affect stored codes or block automatic record migration.

## Statuses

A status is a `string` attribute whose `value_schema` has an `enum` of stable codes plus an `x-attricat-status` annotation. The annotation gives each code a label, an optional color, and optionally the transitions allowed between them:

```yaml
attributes:
  - code: status
    value_type: string
    value_schema: |-
      {
        "type": "string",
        "enum": ["draft", "live", "retired"],
        "x-attricat-status": {
          "version": 1,
          "options": [
            { "code": "draft", "label": "Draft" },
            { "code": "live", "label": "Live", "color": "success" },
            { "code": "retired", "label": "Retired" }
          ],
          "transitions": [
            { "from": null, "to": "draft" },
            { "from": "draft", "to": "live" },
            { "from": "live", "to": "retired" }
          ]
        }
      }
```

- Every `enum` code needs exactly one option, listed in display order. Codes use letters, digits, `_`, and `-`. Labels are text, and can be [translated](/builders/translations/#status-and-choice-labels) with `{{…}}` lexicon references.
- `color` accepts the [tile palette](/reference/blueprint/#top-level) or `default`, `success`, `warning`, `error`, `info`. The old `tone` key still works for those five values. Use only one key. The label is always shown.
- Omit `transitions` to allow any change. With `transitions`, only the listed changes are allowed; an empty array allows none. `null` means "no value": an edge from `null` allows setting the first value (including defaults), and an edge to `null` allows clearing it. Keeping the same value is always allowed.

The web app shows a status as a labeled chip and edits it with a select that disables forbidden choices. Transitions are checked by the server for every writer, including the API, CLI, workflows, history restores, and migrations. They compare effective values, so a value inherited from a parent context counts as the starting point. A forbidden change returns `422 attribute_value_schema_mismatch`.

### Conditions on transitions

An allowed transition can still depend on the data. Add `conditions` to an edge to require something before the change is made, such as a recorded root cause before a nonconformance is closed:

```yaml
attributes:
  - code: status
    value_type: string
    value_schema: |-
      {
        "type": "string",
        "enum": ["open", "closed"],
        "x-attricat-status": {
          "version": 1,
          "options": [
            { "code": "open", "label": "Open" },
            { "code": "closed", "label": "Closed", "color": "success" }
          ],
          "transitions": [
            { "from": null, "to": "open" },
            { "from": "closed", "to": "open" },
            { "from": "open", "to": "closed", "conditions": [
              { "code": "root-cause", "message": "Record the root cause before closing",
                "predicate": { "type": "required", "attribute_code": "root_cause" } },
              { "code": "actions-closed", "message": "Close every corrective action first",
                "predicate": { "type": "referenced_by", "blueprint_code": "corrective_action",
                  "relationship_code": "nonconformance", "max": 0,
                  "predicate": { "type": "one_of", "attribute_code": "state", "values": ["open"] } } }
            ] }
          ]
        }
      }
```

- A condition has a `code`, an optional `message` (1 to 500 characters), and a `predicate`. Predicates are the same as in [rules](/reference/blueprint/#predicates), except `stale`, `unique`, and `acyclic`. An edge has at most 16 conditions.
- Each `from`/`to` edge can be declared only once.
- Conditions are checked on the state the write produces, so filling in `root_cause` and closing in the same save works.
- They are checked in every context where the status changes, by every writer.

If any condition is unmet, the whole write is rejected with `422 transition_conditions_unmet`, listing every unmet condition. Enforcing rules can guard transitions in the same way; see [Enforce a rule](/builders/rules/#enforce-a-rule).

To find out ahead of time which destinations are available, call `GET /v1/records/{id}/status-transitions?context_id=<uuid>` (the default context if you leave it out). It returns each declared transition from the saved status with `allowed` and, when blocked, a `denial_code` and `denial_reason`, plus `unmet`: the unmet conditions and enforcing rules, evaluated on the saved record as if the status had changed. Like a save, it checks the selected context and every context that inherits the status from it, and each unmet entry lists the contexts where it fails. Blocked by conditions shows as `denial_code` `transition_conditions_unmet`.

### Control a record's lifecycle

For controlled documents, inspections, or assessments, a status can also decide who may make a transition, freeze the record once it is final, bind an approval to the exact content that was reviewed, and keep released files for a retention period. [Step 10 of Author a blueprint](/builders/blueprints/#step-10-control-a-records-lifecycle) has a complete example, and [Statuses](/reference/blueprint/#statuses) lists every key.

#### Who may make a transition

A transition can name requirements. The person saving must meet all of them, in addition to `records.write`:

- `permission`: a [permission](/reference/permissions/) they must hold for this record, such as `records.publish`.
- `roles`: they must hold at least one of these roles (built-in or [custom](/operate/workspaces/#roles)), granted for the whole workspace, the blueprint, or this record.
- `separate_from`: separation of duties. They must not be the person who most recently made a transition with one of these `code`s on this record, in this context. For example, whoever submitted a document cannot also approve it. Owners and administrators are exempt, so a workspace with a single member is never stuck waiting for a second person. The status select tells them when they are overriding the rule, and the change is recorded in the status history and audited as `record.separation.waive`. Other roles can be given this through the [`records.unlock` permission](/reference/permissions/).

Give a transition a `code` to name it in `separate_from` and in history. A refused transition returns `403 status_transition_forbidden` or `403 status_separation_of_duties`, and nothing is saved. The status select on the record page disables the transitions you may not make and says why.

The same checks apply to every writer: the API, the CLI, workflows (as the person whose change started the workflow), extensions, and agents (as the person who approved the change). A write with no identifiable person, such as a scheduled job, cannot make a restricted transition.

Requirements always refer to the person saving. They cannot refer to a [user or team attribute](/builders/modeling/#assign-responsibility) on the record, so "only the assignee may close this" cannot be declared.

#### Lock finalized records

`lock` on a status makes content read-only while the record has that status:

- `"lock": "all"` freezes every attribute, relationship, and file except the status itself.
- `"lock": ["title", "procedure"]` freezes only those attributes.

A record cannot be deleted while any of its contexts has a locking status, whichever form the lock takes.

A lock that covers an [`owned_records`](/reference/blueprint/#owned-records) attribute, through `"all"` or by naming it, also freezes the records that are part of this one, such as a released order's lines: they cannot be created, changed or deleted.

Locks are enforced on the server for every write path: the record page, API, CLI, workflows, extensions, agents, value-history restores, file uploads and reorders, and migrations. A rejected write returns `409 record_locked`. The record page shows locked fields as read-only with the reason.

A status that declares a lock needs an explicit `transitions` list, so leaving it is always a named, restricted transition. To correct a released record, make the correction transition first, and then edit. A correction must change only the status. Unlocking is recorded in the audit log as `record.unlock`.

Owners and administrators can always unlock a record, even when the blueprint declares no way out or they hold none of the transition's roles. The record page explains each lock, and **Unlock…** lets them move the status to any of its options. Like a correction, this changes only the status. Transition roles, permissions, separation of duties and conditions are skipped, but the new status still applies its own lock or approval. The change is recorded in the status history as an override and audited as `record.unlock` with `override: true`. Other roles can be given this through the [`records.unlock` permission](/reference/permissions/).

Locks apply per context: a record released in one market can still be edited in another market where it is a draft, as long as the change does not reach the locked market through inheritance.

#### Bind approvals to the reviewed content

`approval` on a status records an approval each time the record enters it: who approved it, when, and a SHA-256 digest of the covered content. `covers` is `"all"` or a list of attributes; covered relationships and files are part of the digest, files by their exact bytes.

When covered content later changes, the approval is voided in the same save, and if the record is still in the approved status it moves to `void_to`. For example, editing the title of an approved document can send it back to review. Changes to attributes that are not covered keep the approval.

Approvals and voids appear in the audit log (`record.approval.record`, `record.approval.void`) and in the **Record control** tab on the record page.

#### Retain released files

`retention_days` on a locked status places a retention hold on every file the locked attributes reference when the record enters that status. Held files are never removed from storage until the hold expires, even if a later correction detaches them. Holds are listed on the record page and in the audit log. See [Retention holds](/operate/workspaces/#retention-holds).

## Constrain the whole record

`record_schema` sees the record as one JSON object. Use it for rules that involve more than one attribute:

```yaml
record_schema: |
  {
    "type": "object",
    "required": ["title", "price"],
    "allOf": [
      {
        "if": { "properties": { "on_sale": { "const": true } }, "required": ["on_sale"] },
        "then": { "required": ["sale_price"] }
      }
    ],
    "dependentRequired": { "discontinued_on": ["replacement"] }
  }
```

The object Attricat validates looks like this:

```json
{
  "title": "Linen shirt",
  "price": 49.0,
  "on_sale": true,
  "sale_price": 39.0,
  "categories": ["e8b7a8d3-c954-4c0f-b658-0f686ba466a3"]
}
```

- Scalar values appear in their JSON form.
- Relationships are arrays of target record UUIDs. Use `minItems` and `maxItems` to require at least one category or at most three tags.
- Attributes with no value are left out, so `required` means "has a value".

The top-level `required`, `properties`, `dependentRequired`, and `dependentSchemas` may only name attributes the blueprint has, including attributes selected from mixins. A typo there fails compilation.

`record_schema` is allowed on record blueprints only. A failing record returns `422 record_schema_mismatch`.

## Compare attributes with checks

JSON Schema cannot say "valid until must not be before valid from". Add named checks to the record schema under `x-attricat-checks` instead:

```yaml
record_schema: |
  {
    "type": "object",
    "required": ["title"],
    "x-attricat-checks": [
      { "code": "valid-range", "message": "Valid until must not be before valid from",
        "predicate": { "type": "compare", "attribute_code": "valid_until", "op": "gte", "other_attribute_code": "valid_from" } },
      { "code": "tolerance", "message": "The lower limit must not exceed the upper limit",
        "predicate": { "type": "compare", "attribute_code": "lower_limit", "op": "lte", "other_attribute_code": "upper_limit" } },
      { "code": "not-self-superseding",
        "predicate": { "type": "compare", "attribute_code": "supersedes", "op": "disjoint", "other_attribute_code": "superseded_by" } }
    ]
  }
```

Each check has:

| Key | Description |
| --- | --- |
| `code` | Unique within the list. Reported in errors. |
| `message` | Optional, 1 to 500 characters. Shown when the check fails; otherwise Attricat generates one. |
| `predicate` | Any [predicate](/reference/blueprint/#predicates) except `stale`, `unique`, and `acyclic`, which cannot run during a save. |

A blueprint can have at most 32 checks. They are type-checked when the blueprint is compiled: an unknown attribute, an ordering comparison on a string, or a comparison of a date with a number fails with `422 invalid_blueprint_definition`.

A comparison with a missing value passes, so `valid-range` above only applies once both dates are set. Make the attributes required, or add a `required` predicate, when they must be filled in.

Checks run after the JSON Schema, on every write path: the API, the CLI, the web app, workflows, migrations, history restores, and context moves. Like the schema, they are checked in every context. A failing write returns `422 record_check_failed`, and nothing is saved.

## Check linked records

A check can look one relationship hop away. `linked` checks the records the saved record links to, and `referenced_by` counts the records that link to it.

```yaml
record_schema: |
  {
    "type": "object",
    "x-attricat-checks": [
      { "code": "facility-of-supplier",
        "message": "Every facility must belong to the certificate's supplier",
        "predicate": { "type": "linked", "relationship_code": "facilities",
          "predicate": { "type": "compare", "attribute_code": "supplier", "op": "eq", "subject_attribute_code": "supplier" } } },
      { "code": "approved-facilities",
        "message": "Only approved facilities can be certified",
        "predicate": { "type": "linked", "relationship_code": "facilities",
          "predicate": { "type": "one_of", "attribute_code": "approval_status", "values": ["approved"] } } }
    ]
  }
```

- Inside `linked` and `referenced_by`, `attribute_code` names an attribute of the other record. `subject_attribute_code` names an attribute of the record being saved.
- `quantifier` on `linked` is `all` (the default; satisfied when there are no links), `any`, or `none`.
- Linked records are resolved in the same context as the record being saved. An attribute the linked record does not have counts as missing. Deleted records are ignored.
- A check fails if a relationship has more than 200 linked records, or more than 1,000 records refer to the record being saved.

### Changes to linked records are reported, not rejected

A check runs when its own record is saved. Editing the linked record does not re-check every record that links to it, and is not rejected. If a facility's approval is withdrawn, that change is saved even though certificates link to the facility.

To catch these cases, add a [rule](/builders/rules/) with the same predicate and an `event` trigger. When a linked or referencing record changes, event-triggered rules re-run for up to 100 records that depend on it and record findings. The affected certificate itself cannot be saved again until the problem is fixed, because its own check fails on the next save.

## Enforcing rules

A [data quality rule](/builders/rules/#enforce-a-rule) with an `enforcement` mapping works like a check that can be switched on and off without publishing a new blueprint revision. It rejects violating saves or guarded status transitions with `422 rule_violation`. Use checks for constraints that are part of the model, and enforcing rules for policies a team turns on after a [dry run](/builders/rules/#dry-run-before-enabling).

## Errors and how to fix them

| Code | Status | Meaning |
| --- | --- | --- |
| `record_check_failed` | 422 | An `x-attricat-checks` check fails in some context. |
| `transition_conditions_unmet` | 422 | A status transition's conditions are not met. |
| `rule_violation` | 422 | The write leaves the record violating an enforcing rule. |
| `publication_checks_failed` | 422 | A channel's required checks fail. See [Publishing](/guides/publishing/#require-checks-before-publication). |
| `status_transition_forbidden` | 403 | The transition needs a permission or role you do not have. See [Who may make a transition](#who-may-make-a-transition). |
| `status_separation_of_duties` | 403 | Someone else must make this transition. |
| `record_locked` | 409 | The record's status locks the content you changed, or the record cannot be deleted. Make the correction transition first, or ask an owner or administrator to unlock it. See [Lock finalized records](#lock-finalized-records). |

On a save, checks, conditions, and enforcing rules run in that order, after the JSON Schema, and only the first group that fails is reported. The four `422` errors list up to 50 violations in `error.details.violations`, each with the failing `code`, its `message`, the `contexts` it failed in, and the `attributes` involved. The [API reference](/reference/api/#error-details) describes every field.

In the web app, the record page lists the failed checks with the contexts they failed in, and shows each message on the fields named in `attributes`. A field's message clears once you edit that field. API clients get the same information from `attributes`. To fix the problem, change those attributes in the listed contexts, or fix the linked or referring records the message names. A rejected change stays on its field and is sent again with the next field you save. For a status change, check which conditions are unmet with the [status-transitions endpoint](#conditions-on-transitions).

## Unique keys

A schema checks one record at a time, so it cannot stop two records from getting the same part number. Declare a unique key instead:

```yaml
unique_keys:
  - code: part_number
    attributes: [part_number]

  - code: document_revision
    attributes: [document, revision_label]
```

The second key is composite: a document can have only one revision `B`, but every document can have its own. Text is compared without case or extra whitespace by default, and a record missing one of the key's values is not checked against that key. A conflicting save returns `409 unique_key_conflict` with the record that already holds the value.

See [Unique keys](/reference/blueprint/#unique-keys) for comparison rules, per-context keys, and what happens when you add a key to a blueprint that already has records.

## Generated IDs

A [generated attribute](/reference/blueprint/#generated-values) gives every new record the next number from a counter, such as `INV-2026-00042`. To make sure every record has one and no two records share it, make the attribute required in `record_schema` and declare a unique key on it:

```yaml
record_schema: '{ "type": "object", "required": ["invoice_number"] }'

attributes:
  - code: invoice_number
    value_type: string
    generated:
      format: 'INV-{yyyy}-{n:05}'
      reset: yearly
      time_zone: Europe/Warsaw

  - code: legacy_number
    name: Number in the previous system
    value_type: string

unique_keys:
  - code: invoice_number
    attributes: [invoice_number]
```

The server assigns the value before the record is validated, so `required` is met on every create. The counter never gives out the same number twice; the unique key makes the number a declared business identifier and has the database reject a duplicate, for example if a later `format` change makes new values look like old ones. Nobody can write a generated attribute, so a save that tries returns `422 generated_attribute_readonly`.

Choose `reset` before you publish: later revisions of the blueprint cannot change it, because numbering would restart and repeat numbers already given out. Saving such a revision returns `409 generated_reset_changed`. You can still change `format`, `start`, and `time_zone`.

### Continue numbering after moving from another system

Records you bring over from another system get new numbers like any other record. Keep their old numbers in a separate plain attribute, such as `legacy_number` above, and make it a unique key too if the old numbers must stay unique.

To have new records continue after the old system's last number, raise the counter. For example, if the old system reached `INV-2026-09999`:

```sh
acli blueprint sequences <blueprint-id>
acli blueprint advance-sequence <blueprint-id> invoice_number 10000 --period 2026
```

The next invoice created in 2026 gets `INV-2026-10000`. A counter can only be raised: a lower value returns `409 generated_sequence_not_raised`. Raising needs the `blueprints.publish` permission and is recorded in the audit log. See [Counters](/reference/blueprint/#counters).

## Validation and contexts

A record has a resolved value set in every context, built from its own values plus whatever it inherits. After each change, Attricat validates the record in **every** context, not only the one you edited.

For example, say `title` is required and inherits from the default context. Clearing the default title would leave every child context without one, so the write is rejected even though you were editing the default context.

Moving a context to a new parent is checked the same way: every active record is validated against the new inheritance chain before the move is saved.

## What is not validated

- Visibility tags and `readonly` are presentation hints. They do not stop the API from writing a value.
- `system_tags` and `system_metadata` on records are outside the blueprint and are not schema-checked.
- A newer blueprint revision's schema does not apply to records still on an older revision until they are migrated.
