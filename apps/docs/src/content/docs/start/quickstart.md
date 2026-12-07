---
title: Quickstart
description: Build a small catalog with two linked blueprints, a context, and a published product.
---

This walkthrough takes about fifteen minutes. You will create a category and a product blueprint, add a product in two languages, and publish it to a channel.

You need a workspace where you are an owner or admin. To try Attricat on your own machine, run `curl -fsSL https://docs.attricat.com/install.sh | sh` and sign in with the credentials it prints. See [Try it on your machine](/operate/deployment/#try-it-on-your-machine) for the details.

## 1. Create a category blueprint

Open **Manage → Blueprints → New blueprint** and paste:

```yaml
format_version: 1
code: category
name: Category
kind: record

attributes:
  - code: name
    value_type: string

  - code: parent
    value_type: relationship
    target_blueprint: category
    tree: true
    context_editable: default

views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
```

Save it, then **Publish** revision 1.

`parent` points at another category, and `tree: true` makes categories a tree, so a filter on a category also matches everything under it. Every context shares one tree, so `parent` needs `context_editable: default`. `kind: record` means the blueprint has records of its own; a `mixin` only lends attributes to other blueprints.

## 2. Create a product blueprint

Create a second blueprint:

```yaml
format_version: 1
code: product
name: Product
kind: record
record_schema: '{"type":"object","required":["sku","title"]}'

attributes:
  - code: sku
    value_type: string
    context_editable: default

  - code: title
    value_type: string

  - code: price
    value_type: number
    value_schema: '{"type":"number","minimum":0}'

  - code: categories
    value_type: relationship
    target_blueprint: category

views:
  dropdown_option:
    type: dropdown_option
    fields: [title, sku]
    separator: ' / '
  table:
    type: table
    columns:
      - {field: sku, label: SKU}
      - {field: title}
      - {field: price}
```

Publish it.

`record_schema` requires every product to have a `sku` and a `title`. It is a top-level key at the same indentation as `attributes`. Indented under the last attribute, it would become part of that attribute.

## 3. Add categories

Open the **Record explorer**, choose **Category**, and **Create record** twice:

1. `name` = *Apparel*
2. `name` = *Shirts*, `parent` = *Apparel*

## 4. Add a product

Choose **Product** in the Explorer and create one:

- `sku` = *SH-0001*
- `title` = *Linen shirt*
- `price` = *49*
- `categories` = *Shirts*

Try saving without a title: the record schema rejects it. Try a price of *-1*: the value schema rejects it.

## 5. Add a context

Open **Manage → Contexts → Create context**. Create `PL` under the root, with metadata `{"language": "pl"}`.

Open the product and choose the `PL` tab under **Data**. Every field shows *Inherited from default context*. Set `title` to *Lniana koszula* and leave the field to save it. `sku` is read-only here because it is managed in the default context.

In the Explorer, open **Search scope**, the sliders button next to the blueprint selector, and switch **Context** between `default` and `PL` to see the title change.

## 6. Publish to a channel

Open **Manage → Exports** and turn on **Export channel** for `PL`.

Back on the product, select the `PL` context. The globe icon in the record toolbar shows *Not published*. Choose **Actions → Publish**.

Now change the product's price and leave the field. Attricat withdraws the publication, and the icon shows *Not published* again, because the approved values are no longer the current ones. Choose **Actions → Publish** again to approve the change.

## 7. Try the Explorer

With a few more products and categories:

- search `categories.name:shirts`;
- in the **Browse by** panel, shown on wide screens, pick *Apparel* to include everything under it;
- **Add filter** for `price` less than 50;
- **Save search** to keep the result.

## Next steps

- [Author a blueprint](/builders/blueprints/) covers files, layouts, mixins, and more.
- [Model your catalog](/builders/modeling/) covers when to use a record, an attribute, or a context.
- [Workspace administration](/operate/workspaces/) explains how to invite your team.
