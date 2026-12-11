---
title: Introduction
description: What Attricat is, what it is for, and how its parts fit together.
---

Attricat keeps parts, documents, suppliers and machines in one place, with their change history. It is a system that adapts to your company, not the other way around.

Underneath, it is a catalog for structured product and reference data. You describe your records with versioned **blueprints**, keep values that differ by market, language, or channel in **contexts**, link records with typed **relationships**, and approve what goes out to each channel by **publishing** it.

The server validates every change, records it in the audit log, and keeps the previous values. Integrations, workflows, and AI agents write through the same path as people and pass the same validation.

## What it is good at

- **Catalogs whose shape changes.** A blueprint revision never changes after it is published, and each record stays on the revision it was written under until you migrate it, so adding a required attribute does not invalidate the records you already have.
- **Values that differ by place.** In a context tree (for example market, then channel), you set a value once, child contexts inherit it, and you override it only where it differs.
- **Classifications and taxonomies.** Categories, brands, and materials are records of their own, linked by relationships, so they can be renamed, translated, and arranged in hierarchies.
- **Controlled output.** Publishing approves a record for a channel. A later edit withdraws the approval until someone publishes again, unless the blueprint lets the editor's role keep it.
- **Sandboxed extensions.** Extensions run in a sandbox and can do only what an administrator grants them.

## How the parts fit

| Part | What it is |
| --- | --- |
| **Workspace** | One catalog with its own members, data, and settings. |
| **Blueprint** | A versioned YAML definition of a record type: attributes, validation, and layout. |
| **Record** | One catalog item, such as a product or a category, pinned to a blueprint revision. |
| **Attribute** | A field of a record: text, number, date, relationship, file, and more. |
| **Context** | A place where values can differ, arranged in a tree under `default`. |
| **Relationship** | A typed link from one record to others. |
| **Publication channel** | A context enabled for export, where records are approved one by one. |
| **Rule** | A data-quality check that reports findings. |
| **Workflow** | A small automation that tags or updates a record after an event, on a schedule, or when someone starts it. |
| **Extension** | A package adding server logic, UI, attribute types, or integrations. |
| **Solution pack** | An archive that sets up a workspace for a use case. |
| **Agent** | An AI assistant that reads the catalog and proposes changes for approval. |

[Core concepts](/start/concepts/) explains each of these in more depth.

## Where to go next

- New to Attricat? Follow the [Quickstart](/start/quickstart/) to build a small catalog.
- Designing a catalog? Read [Model your catalog](/builders/modeling/) and [Author a blueprint](/builders/blueprints/).
- Running Attricat? Start with [Deploy Attricat](/operate/deployment/) and the [configuration reference](/reference/configuration/).
- Building an integration? See the [API reference](/reference/api/), the [CLI](/reference/cli/), and [Build an extension](/extensions/build/).
