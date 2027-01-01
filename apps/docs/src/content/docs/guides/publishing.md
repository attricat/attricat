---
title: Publishing
description: Approve records for export per channel, and understand when an approval is withdrawn.
---

Publishing marks a record as approved by a person for a channel. A downstream system, such as a connector export or a storefront integration, can then send only approved records.

Publication approves the record as it is now; Attricat does not store a copy. If the record changes, Attricat withdraws the approval until someone publishes it again, so a channel receives a record only after someone has reviewed its current state.

## Enable channels

Any context can be a channel. Open **Manage → Exports** and switch **Export channel** on for the contexts you publish to, for example `PL-web` and `DE-web`.

Enabling a channel needs `contexts.write`.

## Publish a record

On the record page, a globe icon in the toolbar shows the record's publication status in the selected context. Its tooltip says **Published**, **Not published** or **Changed since approval**, and who published the record and when. If the selected context is not a channel, it says **Not an export channel**. Switch the context tabs under **Data** to see another channel.

Publish from the record's **Actions** menu:

- **Publish** approves the record for the selected channel. When the record is already published there, the item reads **Republish**.
- **Publish to all channels** approves it for every enabled channel at once.
- **Unpublish** withdraws the approval for the selected channel. It appears when the record is published there, or was until a change withdrew the approval.

After a change to the record or its context withdraws the approval, the status is **Changed since approval**. **Publish** approves the changes. **Unpublish** tells exporters to take down the version they may still show; see [Exports](#exports).

In the Explorer, select a channel as the context to get a **Publication (*context*)** column. Sort it to bring unpublished records to the top. The row menu then also offers **Publish** and, where the record can be unpublished, **Unpublish**.

Publishing needs `records.publish`. The owner and admin roles have it; editors do not.

With the CLI:

```sh
acli record publication list <record-id>
acli record publication publish <record-id> --context-id <channel-context-id>
acli record publication publish-all <record-id>
acli blueprint publish-records-all <blueprint-id> <version>
```

The last command publishes every record of a blueprint revision at once, up to 20,000 records. A revision with more returns `422 bulk_publish_too_large` and nothing is published; publish its records individually.

## Require checks before publication

A channel can refuse records that are not ready, for example a supplier portal that must never receive a product without an SKU or with an expired certificate. In **Manage → Exports**, set the channel's **Publication checks**: **Required rules** and **Require a valid record**. With the API:

```http
PUT /publication-channels/{context_id}
{"enabled": true, "required_rule_codes": ["has-sku", "certificate-valid"], "require_valid_record": true}
```

- `required_rule_codes` lists up to 32 [data quality rule](/builders/rules/) codes. A listed rule applies to a record when a rule with that code is enabled for the record's blueprint, [fits](/builders/rules/#rules-and-blueprint-revisions) the record's blueprint revision, and is not attached to a different context. Rules that do not apply are skipped. Any predicate works, including `unique` and `stale`. Each code must name a rule that exists in the workspace, so a typo is rejected with `422 invalid_input` instead of silently turning the check off.
- `require_valid_record` re-checks the blueprint's record schema and its [checks](/builders/validation/#compare-attributes-with-checks) in the channel context. This catches problems that appear without an edit, such as a `relative_date` check on an expiry date.
- Both are optional. Leaving one out keeps its current setting. `GET /publication-channels` shows them.

Attricat evaluates the checks when someone publishes, in the channel context. It does not use stored findings, so a fix counts at once.

If a check fails, nothing is published and the request returns `422 publication_checks_failed`. `error.details.context` is the channel code, and `error.details.violations` lists the failing rules and checks in the same shape as [validation errors](/builders/validation/#errors-and-how-to-fix-them). This applies to **Publish**, **Publish to all channels**, and publishing all records of a blueprint. In the bulk case, one failing record rejects the whole request, and each violation's `evidence.record_id` names the record.

When the record is not ready for the selected channel, a **Not ready** chip appears next to the publication icon, with the reasons in its tooltip. **Publish** is then disabled in the **Actions** menu. **Publish to all channels** is disabled while any channel is not ready, and lists those channels. To check readiness from the API without publishing, call `GET /records/{id}/publications/readiness`. It returns each enabled channel with `ready` and its `violations`. Fix the listed attributes, or the linked records the messages name, then publish again.

## What withdraws a publication

By default, any change to a record withdraws all of its channel publications: values, relationships, files, system metadata, and blueprint upgrades. On the record page each field is saved as its own change, so saving the first field withdraws the publications.

Changing or deleting a context withdraws the publications in that channel, because it can change what every record resolves to there.

Deleting a record withdraws all of its publications.

## Keep publication after trusted edits

A blueprint can name roles whose edits keep existing publications:

```yaml
publication:
  retain_on_edit_roles: [admin, product_owner]
```

The roles must exist when the blueprint revision is published. This setting does not let anyone edit or publish; they still need those permissions. It does not apply to context changes or deletions, which always withdraw.

A retained edit still has to pass each channel's [publication checks](#require-checks-before-publication). After the edit, Attricat re-runs the checks of every channel the record is published to and withdraws the publications whose checks now fail. The others stay published. For example, removing the SKU keeps the publication in a channel without checks but withdraws it from a channel that requires `has-sku`.

## Exports

Connector export jobs declared on a blueprint run once per enabled channel and include only records published to that channel at the time each page is read. A record unpublished during an export drops out of the pages that follow. Data already sent to an external system cannot be recalled. See [Connector jobs](/reference/blueprint/#connector-jobs).

Marketplace and storefront exporters can also withdraw a record from the destination after it is unpublished or deleted. When a change to the record or its context withdrew the approval, an exporter can instead leave the last approved version live until someone publishes the record again; whether it does depends on the extension. To take such an item down, choose **Unpublish**, or delete the record. Each record's export status is on its [Exports tab](/guides/records/#exports).
