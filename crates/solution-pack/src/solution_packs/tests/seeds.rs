//! Seed resources: rules, workflows, contexts, channels, saved searches and prerequisites.

use super::*;

pub(super) const DOCUMENT_BLUEPRINT: &[u8] = br#"
format_version: 1
code: document
name: Document
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: summary
    value_type: string
    context_editable: all
  - code: internal_note
    value_type: string
    context_editable: default
  - code: scan
    value_type: file
    cardinality: one
    image_only: true
  - code: evidence
    value_type: file
    cardinality: many
"#;

pub(super) const EU_CONTEXT: &[u8] =
    br#"{"format_version":1,"kind":"solution_pack_context","data":{"region":"eu"}}"#;

pub(super) const PL_CONTEXT: &[u8] = br#"{"format_version":1,"kind":"solution_pack_context","data":{"language":"pl"},"parent":"contexts/eu","publication_channel":{"enabled":true}}"#;

pub(super) const NAME_RULE: &[u8] = br#"
format_version: 1
code: name-required
name: Products have a name
severity: error
blueprint: blueprints/product
context: contexts/pl
enabled: true
triggers:
  - type: manual
predicate:
  type: required
  attribute_code: name
"#;

pub(super) const REVIEW_WORKFLOW: &[u8] = br#"
format_version: 2
code: mark-reviewed
name: Mark reviewed
enabled: false
triggers:
  - type: manual
actions:
  - type: system_tags_add
    tags: [reviewed]
"#;

pub(super) const UNNAMED_SEARCH: &[u8] = br#"{"format_version":1,"kind":"solution_pack_saved_search","name":"Unnamed products","description":"Products without a name","state":{"blueprint":"blueprints/product","context":"contexts/pl","sort":{"field":"categories.name","direction":"asc"},"attributeFilters":[{"field":"name","operator":"eq","value":""}],"relationshipFacets":[{"field":"categories","targetBlueprint":"blueprints/category"}],"browseBy":"categories","locked":false}}"#;

/// The name rule with its trailing `predicate` mapping replaced by `tail`,
/// which is top-level YAML starting with `predicate:`.
pub(super) fn rule_with_predicate(tail: &str) -> Vec<u8> {
    let rule = String::from_utf8(NAME_RULE.to_vec()).unwrap();
    let predicate = "predicate:\n  type: required\n  attribute_code: name\n";
    assert!(rule.ends_with(predicate));
    format!("{}{tail}", rule.strip_suffix(predicate).unwrap()).into_bytes()
}

pub(super) fn replace_seed_file(
    manifest: &mut Value,
    files: &mut [(&'static str, &'static [u8])],
    kind: &str,
    path: &'static str,
    bytes: &'static [u8],
) {
    let entry = manifest["resources"][kind]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|resource| resource["path"] == path)
        .unwrap();
    entry["sha256"] = json!(digest(bytes));
    files
        .iter_mut()
        .find(|(candidate, _)| *candidate == path)
        .unwrap()
        .1 = bytes;
}

#[test]
fn predicates_resolve_and_rewrite_pack_blueprint_codes() {
    let (mut manifest, mut files) = seed_manifest();
    // A nested `linked` code belongs to the linked blueprint, not to the
    // rule's own; a `referenced_by` source is a pack-local blueprint code.
    let rule = rule_with_predicate(
        "predicate:\n  type: all_of\n  predicates:\n    - type: linked\n      relationship_code: categories\n      predicate: {type: required, attribute_code: products}\n    - type: referenced_by\n      blueprint_code: category\n      relationship_code: products\n      min: 1\n",
    );
    replace_seed_file(
        &mut manifest,
        &mut files,
        "rules",
        "rules/name-required.yaml",
        Box::leak(rule.into_boxed_slice()),
    );
    let product = String::from_utf8(PRODUCT_BLUEPRINT.to_vec()).unwrap().replace(
        "kind: record\n",
        "kind: record\nrecord_schema: '{\"type\":\"object\",\"x-attricat-checks\":[{\"code\":\"in_category\",\"predicate\":{\"type\":\"referenced_by\",\"blueprint_code\":\"category\",\"relationship_code\":\"products\",\"min\":1}}]}'\n",
    );
    let product: &'static [u8] = Box::leak(product.into_bytes().into_boxed_slice());
    replace_seed_file(
        &mut manifest,
        &mut files,
        "blueprints",
        "blueprints/product.yaml",
        product,
    );
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &seed_workspace(SeedWorkspaceSnapshot::default()),
    )
    .unwrap();
    assert!(plan.ready, "{:?}", plan.actions);
    let definition = action(&plan, "rules/name-required")
        .normalized_payload
        .as_ref()
        .unwrap()["definition"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        definition.contains("blueprint_code: ecom_category"),
        "{definition}"
    );
    assert!(attricat_rules::compile(&definition).is_ok());
    let blueprint = action(&plan, "blueprints/product")
        .normalized_payload
        .as_ref()
        .unwrap()["definition"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(blueprint.contains("ecom_category"), "{blueprint}");

    let unknown = String::from_utf8(product.to_vec()).unwrap().replace(
        "\"blueprint_code\":\"category\"",
        "\"blueprint_code\":\"missing\"",
    );
    replace_seed_file(
        &mut manifest,
        &mut files,
        "blueprints",
        "blueprints/product.yaml",
        Box::leak(unknown.into_bytes().into_boxed_slice()),
    );
    assert_invalid(&archive(&manifest, &files), "the pack does not declare");
}

#[test]
fn channels_require_rules_by_physical_code_and_enforcing_rules_on_mapped_blueprints_wait() {
    let (mut manifest, mut files) = seed_manifest();
    let context = String::from_utf8(PL_CONTEXT.to_vec()).unwrap().replace(
        "{\"enabled\":true}",
        "{\"enabled\":true,\"required_rules\":[\"rules/name-required\"],\"require_valid_record\":true}",
    );
    replace_seed_file(
        &mut manifest,
        &mut files,
        "contexts",
        "contexts/pl.json",
        Box::leak(context.into_bytes().into_boxed_slice()),
    );
    let rule = rule_with_predicate(
        "predicate:\n  type: required\n  attribute_code: name\nenforcement:\n  on_save: true\n",
    );
    replace_seed_file(
        &mut manifest,
        &mut files,
        "rules",
        "rules/name-required.yaml",
        Box::leak(rule.into_boxed_slice()),
    );
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let plan = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &seed_workspace(SeedWorkspaceSnapshot::default()),
    )
    .unwrap();
    let channel = action(&plan, "channels/pl")
        .normalized_payload
        .clone()
        .unwrap();
    assert_eq!(
        channel["required_rule_codes"],
        json!(["ecom_name-required"])
    );
    assert_eq!(channel["require_valid_record"], json!(true));
    // A newly created blueprint has no records, so the rule is enabled.
    let rule = action(&plan, "rules/name-required");
    assert_eq!(
        rule.normalized_payload.as_ref().unwrap()["enabled"],
        json!(true)
    );
    assert_eq!(rule.summary["enable_deferred_reason"], Value::Null);

    let existing = |hash: String| ExistingBlueprintSnapshot {
        id: uuid::Uuid::from_u128(9),
        code: "shared_product".into(),
        version: 2,
        kind: "record".into(),
        canonical_definition_hash: hash,
        definition_hash: "0".repeat(64),
    };
    let mut workspace = seed_workspace(SeedWorkspaceSnapshot::default());
    workspace.physical_codes.insert("shared_product".to_owned());
    workspace.existing_blueprints =
        BTreeMap::from([("blueprints/product".to_owned(), existing("0".repeat(64)))]);
    let probe =
        build_solution_pack_plan(&pack, "ecom", BlueprintPublication::Publish, &workspace).unwrap();
    let hash = probe.blueprint_canonical_definition_hashes["blueprints/product"].clone();
    workspace.existing_blueprints =
        BTreeMap::from([("blueprints/product".to_owned(), existing(hash))]);
    let plan =
        build_solution_pack_plan(&pack, "ecom", BlueprintPublication::Publish, &workspace).unwrap();
    assert_eq!(
        action(&plan, "blueprints/product").action,
        PlanActionKind::Map
    );
    let rule = action(&plan, "rules/name-required");
    assert_eq!(rule.action, PlanActionKind::Create);
    assert_eq!(
        rule.normalized_payload.as_ref().unwrap()["enabled"],
        json!(false)
    );
    assert_eq!(rule.summary["requested_enabled"], json!(true));
    assert_eq!(
        rule.summary["enable_deferred_reason"],
        json!("enforcing_rule_requires_dry_run")
    );
}

pub(super) fn seed_manifest() -> (Value, Vec<(&'static str, &'static [u8])>) {
    let mut manifest = manifest_value();
    manifest["resources"]["contexts"] = json!([
        resource("contexts/pl", "contexts/pl.json", PL_CONTEXT),
        resource("contexts/eu", "contexts/eu.json", EU_CONTEXT),
    ]);
    manifest["resources"]["rules"] = json!([resource(
        "rules/name-required",
        "rules/name-required.yaml",
        NAME_RULE
    )]);
    manifest["resources"]["workflows"] = json!([resource(
        "workflows/mark-reviewed",
        "workflows/mark-reviewed.yaml",
        REVIEW_WORKFLOW
    )]);
    manifest["resources"]["saved_searches"] = json!([resource(
        "saved-searches/unnamed",
        "saved-searches/unnamed.json",
        UNNAMED_SEARCH
    )]);
    let mut files = valid_files();
    files.extend([
        ("contexts/pl.json", PL_CONTEXT),
        ("contexts/eu.json", EU_CONTEXT),
        ("rules/name-required.yaml", NAME_RULE),
        ("workflows/mark-reviewed.yaml", REVIEW_WORKFLOW),
        ("saved-searches/unnamed.json", UNNAMED_SEARCH),
    ]);
    (manifest, files)
}

pub(super) fn seed_workspace(seed: SeedWorkspaceSnapshot) -> PlanningWorkspaceSnapshot {
    PlanningWorkspaceSnapshot {
        workspace_id: uuid::Uuid::nil(),
        catalog_epoch: 0,
        physical_codes: BTreeSet::from(["default".to_owned()]),
        existing_blueprints: BTreeMap::new(),
        existing_presentation_assets: BTreeMap::new(),
        installed_extensions: BTreeMap::new(),
        explore_navigation: Vec::new(),
        explore_navigation_valid: true,
        extension_layout: json!({"version":1,"outlets":{}}),
        extension_layout_valid: true,
        role_codes: BTreeSet::new(),
        published_record_codes: BTreeSet::new(),
        seed,
    }
}

pub(super) fn action<'a>(plan: &'a SolutionPackPlanDraft, key: &str) -> &'a PlannedAction {
    plan.actions
        .iter()
        .find(|action| action.logical_key == key)
        .unwrap_or_else(|| panic!("missing action {key}"))
}

pub(super) fn mapping<'a>(plan: &'a SolutionPackPlanDraft, key: &str) -> &'a PlannedMapping {
    plan.mappings
        .iter()
        .find(|mapping| mapping.logical_key == key)
        .unwrap_or_else(|| panic!("missing mapping {key}"))
}

#[test]
fn seed_resources_plan_with_physical_references_in_dependency_order() {
    let (manifest, files) = seed_manifest();
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    assert!(pack.rule("rules/name-required").unwrap().enabled);
    let plan = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &seed_workspace(SeedWorkspaceSnapshot::default()),
    )
    .unwrap();
    assert!(plan.ready, "{:?}", plan.actions);
    assert_eq!(plan.mappings.len(), plan.actions.len());
    let order = plan
        .actions
        .iter()
        .map(|action| action.logical_key.as_str())
        .collect::<Vec<_>>();
    let position = |key: &str| {
        order
            .iter()
            .position(|candidate| *candidate == key)
            .unwrap()
    };
    assert!(position("contexts/eu") < position("contexts/pl"));
    assert!(position("contexts/pl") < position("blueprints/product"));
    assert!(position("blueprints/product") < position("rules/name-required"));
    // Channels follow the rules they can require.
    assert!(position("rules/name-required") < position("channels/pl"));

    let eu = mapping(&plan, "contexts/eu");
    let pl = mapping(&plan, "contexts/pl");
    let product = mapping(&plan, "blueprints/product");
    assert_eq!(pl.target_code, "ecom_pl");
    let pl_action = action(&plan, "contexts/pl");
    assert_eq!(pl_action.action, PlanActionKind::Create);
    assert_eq!(
        pl_action.normalized_payload.as_ref().unwrap()["parent_id"],
        json!(eu.target_id)
    );
    assert_eq!(
        action(&plan, "channels/pl").normalized_payload,
        Some(json!({
            "context_id": pl.target_id,
            "context_code": "ecom_pl",
            "enabled": true,
            "required_rule_codes": [],
            "require_valid_record": false,
        }))
    );

    let rule = action(&plan, "rules/name-required");
    assert_eq!(rule.action, PlanActionKind::Create);
    let payload = rule.normalized_payload.as_ref().unwrap();
    assert_eq!(payload["blueprint_id"], json!(product.target_id));
    // A rule applies to every revision of its blueprint.
    assert!(payload.get("blueprint_version").is_none());
    assert_eq!(payload["context_id"], json!(pl.target_id));
    assert_eq!(payload["enabled"], json!(true));
    let definition = payload["definition"].as_str().unwrap();
    assert!(definition.contains("code: ecom_name-required"));
    assert!(!definition.contains("blueprint"));
    assert!(attricat_rules::compile(definition).is_ok());
    assert_eq!(
        mapping(&plan, "rules/name-required").target_code,
        "ecom_name-required"
    );

    let workflow = action(&plan, "workflows/mark-reviewed");
    let payload = workflow.normalized_payload.as_ref().unwrap();
    assert_eq!(payload["enabled"], json!(false));
    assert!(
        attricat_workflow::compile(payload["definition"].as_str().unwrap())
            .unwrap()
            .code
            == "ecom_mark-reviewed"
    );

    let search = action(&plan, "saved-searches/unnamed");
    assert_eq!(
        search.normalized_payload.as_ref().unwrap()["state"],
        json!({
            "blueprint": "ecom_product",
            "context": "ecom_pl",
            "sort": {"field": "categories.name", "direction": "asc"},
            "attributeFilters": [{"field": "name", "operator": "eq", "value": ""}],
            "relationshipFacets": [{"field": "categories", "targetBlueprint": "ecom_category"}],
            "browseBy": "categories",
        })
    );
    assert_eq!(
        search.normalized_payload.as_ref().unwrap()["visibility"],
        "workspace"
    );
}

#[test]
fn seed_resources_respect_publication_mapping_and_existing_codes() {
    let (manifest, files) = seed_manifest();
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let draft = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Draft,
        &seed_workspace(SeedWorkspaceSnapshot::default()),
    )
    .unwrap();
    assert!(!draft.ready);
    let rule = action(&draft, "rules/name-required");
    assert_eq!(
        (rule.action, rule.reason_code),
        (PlanActionKind::Blocked, "blueprint_not_published")
    );
    assert_eq!(
        action(&draft, "saved-searches/unnamed").action,
        PlanActionKind::Create
    );

    let existing_id = uuid::Uuid::from_u128(7);
    for (enabled, expected) in [
        (Some(true), (PlanActionKind::Satisfied, "exact_match")),
        (None, (PlanActionKind::Create, "target_absent")),
        (
            Some(false),
            (PlanActionKind::Conflict, "publication_channel_mismatch"),
        ),
    ] {
        let plan = build_solution_pack_plan(
            &pack,
            "ecom",
            BlueprintPublication::Publish,
            &seed_workspace(SeedWorkspaceSnapshot {
                existing_contexts: BTreeMap::from([(
                    "contexts/pl".to_owned(),
                    crate::solution_pack_seeds::ExistingContextSnapshot {
                        id: existing_id,
                        code: "PL".to_owned(),
                        publication_channel: enabled.map(|enabled| {
                            crate::solution_pack_seeds::ExistingPublicationChannel {
                                enabled,
                                required_rule_codes: Vec::new(),
                                require_valid_record: false,
                            }
                        }),
                    },
                )]),
                rule_codes: BTreeSet::from(["ecom_name-required".to_owned()]),
                ..Default::default()
            }),
        )
        .unwrap();
        let context = action(&plan, "contexts/pl");
        assert_eq!(
            (context.action, context.reason_code),
            (PlanActionKind::Map, "existing_context_selected")
        );
        let channel = action(&plan, "channels/pl");
        assert_eq!((channel.action, channel.reason_code), expected);
        let rule = action(&plan, "rules/name-required");
        assert_eq!(
            (rule.action, rule.reason_code),
            (PlanActionKind::Conflict, "target_code_exists")
        );
        assert_eq!(
            action(&plan, "saved-searches/unnamed")
                .normalized_payload
                .as_ref()
                .unwrap()["state"]["context"],
            "PL"
        );
    }

    let conflict = build_solution_pack_plan(
        &pack,
        "ecom",
        BlueprintPublication::Publish,
        &PlanningWorkspaceSnapshot {
            physical_codes: BTreeSet::from(["ecom_eu".to_owned()]),
            ..seed_workspace(SeedWorkspaceSnapshot::default())
        },
    )
    .unwrap();
    assert_eq!(
        action(&conflict, "contexts/eu").action,
        PlanActionKind::Conflict
    );
    let child = action(&conflict, "contexts/pl");
    assert_eq!(
        (child.action, child.reason_code),
        (PlanActionKind::Blocked, "dependency_not_creatable")
    );
    assert_eq!(
        action(&conflict, "rules/name-required").action,
        PlanActionKind::Blocked
    );
    assert_eq!(
        action(&conflict, "saved-searches/unnamed").action,
        PlanActionKind::Blocked
    );
}

#[test]
fn invalid_seed_resources_are_rejected_offline() {
    let cases: Vec<(&str, &str, Vec<u8>, &str)> = vec![
        (
            "rules",
            "rules/name-required.yaml",
            String::from_utf8(NAME_RULE.to_vec())
                .unwrap()
                .replace("attribute_code: name", "attribute_code: missing")
                .into_bytes(),
            "unknown attribute 'missing'",
        ),
        (
            "rules",
            "rules/name-required.yaml",
            String::from_utf8(NAME_RULE.to_vec())
                .unwrap()
                .replace("blueprints/product", "blueprints/missing")
                .into_bytes(),
            "undeclared blueprint",
        ),
        (
            "rules",
            "rules/name-required.yaml",
            String::from_utf8(NAME_RULE.to_vec())
                .unwrap()
                .replace("enabled: true\n", "")
                .into_bytes(),
            "must declare boolean 'enabled'",
        ),
        (
            "workflows",
            "workflows/mark-reviewed.yaml",
            String::from_utf8(REVIEW_WORKFLOW.to_vec())
                .unwrap()
                .replace(
                    "  - type: manual",
                    "  - type: schedule\n    cron: '0 0 * * * *'\n    timezone: UTC\n    target_record_id: '00000000-0000-0000-0000-000000000001'",
                )
                .into_bytes(),
            "schedule trigger",
        ),
        (
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace("\"locked\":false", "\"version\":1")
                .into_bytes(),
            "cannot be seeded",
        ),
        (
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace(
                    "\"targetBlueprint\":\"blueprints/category\"",
                    "\"selectedIds\":[\"00000000-0000-0000-0000-000000000001\"]",
                )
                .into_bytes(),
            "selected record IDs",
        ),
        (
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace("categories.name", "categories.missing")
                .into_bytes(),
            "unknown attribute 'missing'",
        ),
        (
            // A sort follows the blueprint's own relationships, never back
            // through the records linking to it.
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace("\"field\":\"categories.name\"", "\"field\":\"category.name\"")
                .into_bytes(),
            "'category'",
        ),
        (
            "rules",
            "rules/name-required.yaml",
            rule_with_predicate(
                "predicate:\n  type: referenced_by\n  blueprint_code: missing\n  relationship_code: products\n  min: 1\n",
            ),
            "not a pack record blueprint",
        ),
        (
            "rules",
            "rules/name-required.yaml",
            rule_with_predicate(
                "predicate:\n  type: referenced_by\n  blueprint_code: category\n  relationship_code: name\n  min: 1\n",
            ),
            "unknown relationship 'name'",
        ),
        (
            "rules",
            "rules/name-required.yaml",
            rule_with_predicate(
                "predicate:\n  type: compare\n  attribute_code: name\n  op: eq\n  other_attribute_code: missing\n",
            ),
            "unknown attribute 'missing'",
        ),
        (
            "rules",
            "rules/name-required.yaml",
            rule_with_predicate(
                "predicate:\n  type: required\n  attribute_code: name\nenforcement:\n  on_save: false\n  transitions:\n    - {attribute_code: missing, to: done}\n",
            ),
            "enforcement attribute 'missing' is not a status attribute",
        ),
        (
            "workflows",
            "workflows/mark-reviewed.yaml",
            String::from_utf8(REVIEW_WORKFLOW.to_vec())
                .unwrap()
                .replace(
                    "actions:\n  - type: system_tags_add\n    tags: [reviewed]",
                    "actions:\n  - type: referencing_records_update\n    relationship_attribute: categories\n    max_targets: 5\n    actions:\n      - type: attribute_write\n        attribute_code: products\n        fixed: x",
                )
                .into_bytes(),
            "writes attribute 'products'",
        ),
        (
            "workflows",
            "workflows/mark-reviewed.yaml",
            String::from_utf8(REVIEW_WORKFLOW.to_vec())
                .unwrap()
                .replace(
                    "actions:\n  - type: system_tags_add\n    tags: [reviewed]",
                    "actions:\n  - type: referencing_records_update\n    relationship_attribute: name\n    max_targets: 5\n    actions:\n      - type: system_tags_add\n        tags: [x]",
                )
                .into_bytes(),
            "follows relationship 'name'",
        ),
        (
            "workflows",
            "workflows/mark-reviewed.yaml",
            String::from_utf8(REVIEW_WORKFLOW.to_vec())
                .unwrap()
                .replace(
                    "triggers:\n  - type: manual",
                    "triggers:\n  - event_type: record.updated.v1\n    blueprints: [missing]",
                )
                .into_bytes(),
            "names blueprint 'missing'",
        ),
        (
            "workflows",
            "workflows/mark-reviewed.yaml",
            String::from_utf8(REVIEW_WORKFLOW.to_vec())
                .unwrap()
                .replace(
                    "triggers:\n  - type: manual\nactions:\n  - type: system_tags_add\n    tags: [reviewed]",
                    "triggers:\n  - event_type: record.updated.v1\n    blueprints: [category]\nactions:\n  - type: referencing_records_update\n    relationship_attribute: categories\n    max_targets: 5\n    actions:\n      - type: attribute_write\n        attribute_code: categories\n        fixed: x\n  - type: attribute_write\n    attribute_code: categories\n    fixed: x",
                )
                .into_bytes(),
            "writes attribute 'categories'",
        ),
        (
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace(
                    "categories.name",
                    "categories.products.categories.products.name",
                )
                .into_bytes(),
            "more than 3 relationship hops",
        ),
        (
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace(
                    "\"targetBlueprint\":\"blueprints/category\"",
                    "\"targetBlueprint\":\"blueprints/product\"",
                )
                .into_bytes(),
            "cannot target 'blueprints/product'",
        ),
        (
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace("\"browseBy\":\"categories\"", "\"browseBy\":\"name\"")
                .into_bytes(),
            "browseBy 'name' segment 'name' must be a relationship",
        ),
        (
            "saved_searches",
            "saved-searches/unnamed.json",
            String::from_utf8(UNNAMED_SEARCH.to_vec())
                .unwrap()
                .replace(
                    "\"targetBlueprint\":\"blueprints/category\"",
                    "\"targetBlueprint\":\"blueprints/category\",\"hierarchyField\":\"name\"",
                )
                .into_bytes(),
            "hierarchyField 'name' must be a self-targeting relationship",
        ),
        (
            "contexts",
            "contexts/pl.json",
            String::from_utf8(PL_CONTEXT.to_vec())
                .unwrap()
                .replace(
                    "{\"enabled\":true}",
                    "{\"enabled\":true,\"required_rules\":[\"rules/missing\"]}",
                )
                .into_bytes(),
            "requires undeclared rule 'rules/missing'",
        ),
        (
            "contexts",
            "contexts/eu.json",
            br#"{"format_version":1,"kind":"solution_pack_context","parent":"contexts/pl"}"#
                .to_vec(),
            "cycle",
        ),
        (
            "contexts",
            "contexts/eu.json",
            br#"{"format_version":1,"code":"eu","data":{}}"#.to_vec(),
            "not strict JSON",
        ),
    ];
    for (kind, path, bytes, expected) in cases {
        let (mut manifest, files) = seed_manifest();
        let resources = manifest["resources"][kind].as_array_mut().unwrap();
        let entry = resources
            .iter_mut()
            .find(|resource| resource["path"] == path)
            .unwrap();
        entry["sha256"] = json!(digest(&bytes));
        let files = files
            .into_iter()
            .map(|(candidate, content)| {
                if candidate == path {
                    (candidate, bytes.as_slice())
                } else {
                    (candidate, content)
                }
            })
            .collect::<Vec<_>>();
        assert_invalid(&archive(&manifest, &files), expected);
    }

    let (mut manifest, files) = seed_manifest();
    manifest["resources"]["rules"][0]["reuse"] =
        json!({"prerequisite": "prerequisites/base", "blueprint": "blueprints/product"});
    assert_invalid(
        &archive(&manifest, &files),
        "cannot declare blueprint reuse",
    );
}

pub(super) fn prerequisite_archive() -> Vec<u8> {
    let mut manifest = manifest_value();
    manifest["prerequisites"] =
        json!([{"key": "prerequisites/base", "id": "attricat.base", "version": "^1.2"}]);
    manifest["resources"]["blueprints"][1]["reuse"] =
        json!({"prerequisite": "prerequisites/base", "blueprint": "blueprints/category"});
    archive(&manifest, &valid_files())
}

#[test]
fn prerequisites_are_declared_and_reused_blueprints_must_match_exactly() {
    let mut manifest = manifest_value();
    manifest["prerequisites"] =
        json!([{"key": "prerequisites/base", "id": "attricat.base", "version": "^1.2"}]);
    assert_invalid(&archive(&manifest, &valid_files()), "is not reused");
    manifest["resources"]["blueprints"][1]["reuse"] =
        json!({"prerequisite": "prerequisites/other", "blueprint": "blueprints/category"});
    assert_invalid(
        &archive(&manifest, &valid_files()),
        "undeclared prerequisite",
    );
    manifest["prerequisites"][0]["id"] = json!("attricat.ecommerce");
    manifest["resources"]["blueprints"][1]["reuse"]["prerequisite"] = json!("prerequisites/base");
    assert_invalid(&archive(&manifest, &valid_files()), "the pack itself");

    let pack = ValidatedSolutionPack::from_tar_zst(&prerequisite_archive()).unwrap();
    assert!(
        validate_blueprint_mapping_requests(
            &pack,
            &[BlueprintMappingRequest {
                key: "blueprints/category".into(),
                code: "shared_category".into(),
            }],
        )
        .unwrap_err()
        .to_string()
        .contains("reused from a prerequisite")
    );
    for (resolution, reason) in [
        (
            crate::solution_pack_seeds::PrerequisiteResolution::Missing,
            "prerequisite_missing",
        ),
        (
            crate::solution_pack_seeds::PrerequisiteResolution::Incompatible {
                versions: vec!["2.0.0".into()],
            },
            "prerequisite_incompatible",
        ),
    ] {
        let plan = build_solution_pack_plan(
            &pack,
            "shop",
            BlueprintPublication::Publish,
            &seed_workspace(SeedWorkspaceSnapshot {
                prerequisites: BTreeMap::from([("prerequisites/base".to_owned(), resolution)]),
                ..Default::default()
            }),
        )
        .unwrap();
        assert!(!plan.ready);
        let prerequisite = action(&plan, "prerequisites/base");
        assert_eq!(
            (prerequisite.action, prerequisite.reason_code),
            (PlanActionKind::Blocked, reason)
        );
        let category = action(&plan, "blueprints/category");
        assert_eq!(
            (category.action, category.reason_code),
            (PlanActionKind::Blocked, "prerequisite_unavailable")
        );
        assert_eq!(
            action(&plan, "blueprints/product").action,
            PlanActionKind::Blocked
        );
    }

    let application_id = uuid::Uuid::from_u128(42);
    let satisfied = || SeedWorkspaceSnapshot {
        prerequisites: BTreeMap::from([(
            "prerequisites/base".to_owned(),
            crate::solution_pack_seeds::PrerequisiteResolution::Satisfied {
                application_id,
                pack_version: "1.4.0".into(),
            },
        )]),
        ..Default::default()
    };
    let unavailable = build_solution_pack_plan(
        &pack,
        "shop",
        BlueprintPublication::Publish,
        &seed_workspace(satisfied()),
    )
    .unwrap();
    assert_eq!(
        action(&unavailable, "prerequisites/base").action,
        PlanActionKind::Map
    );
    assert_eq!(
        action(&unavailable, "blueprints/category").reason_code,
        "prerequisite_blueprint_unavailable"
    );

    let existing = |hash: String| ExistingBlueprintSnapshot {
        id: uuid::Uuid::from_u128(9),
        code: "base_category".into(),
        version: 3,
        kind: "record".into(),
        canonical_definition_hash: hash,
        definition_hash: "0".repeat(64),
    };
    let mut workspace = seed_workspace(satisfied());
    workspace.existing_blueprints =
        BTreeMap::from([("blueprints/category".to_owned(), existing("0".repeat(64)))]);
    let incompatible =
        build_solution_pack_plan(&pack, "shop", BlueprintPublication::Publish, &workspace).unwrap();
    assert_eq!(
        action(&incompatible, "blueprints/category").reason_code,
        "prerequisite_blueprint_incompatible"
    );
    let exact_hash =
        incompatible.blueprint_canonical_definition_hashes["blueprints/category"].clone();
    workspace.existing_blueprints =
        BTreeMap::from([("blueprints/category".to_owned(), existing(exact_hash))]);
    let reused =
        build_solution_pack_plan(&pack, "shop", BlueprintPublication::Publish, &workspace).unwrap();
    assert!(reused.ready, "{:?}", reused.actions);
    let category = action(&reused, "blueprints/category");
    assert_eq!(
        (category.action, category.reason_code),
        (PlanActionKind::Map, "prerequisite_blueprint_match")
    );
    assert_eq!(
        category.summary["reuse"],
        json!({"prerequisite": "prerequisites/base", "blueprint": "blueprints/category"})
    );
    let product = action(&reused, "blueprints/product");
    assert_eq!(product.action, PlanActionKind::Create);
    assert!(
        product.normalized_payload.as_ref().unwrap()["definition"]
            .as_str()
            .unwrap()
            .contains("target_blueprint: base_category")
    );
    assert_eq!(
        mapping(&reused, "prerequisites/base").snapshot["pack_version"],
        "1.4.0"
    );
}

#[test]
fn published_seed_schemas_accept_the_seed_fixtures() {
    let schema = |source: &str| -> Value {
        let schema = serde_json::from_str(source).unwrap();
        attricat_validation::validate_json_schema_definition(&schema).unwrap();
        schema
    };
    let accepts = |schema: &Value, value: &Value| {
        attricat_validation::validate_json_schema(schema, value)
            .unwrap()
            .is_empty()
    };
    let manifest = schema(include_str!(
        "../../../../../contracts/solution-pack-manifest-v1.schema.json"
    ));
    let (mut seeds, _) = seed_manifest();
    seeds["prerequisites"] =
        json!([{"key": "prerequisites/base", "id": "attricat.base", "version": "^1.2"}]);
    seeds["resources"]["blueprints"][1]["reuse"] =
        json!({"prerequisite": "prerequisites/base", "blueprint": "blueprints/category"});
    seeds["resources"]["sample_data"] = json!({
        "key": "sample-data/default",
        "path": "sample-data/sample-data.json",
        "sha256": "0".repeat(64),
        "files": [{"path": "sample-data/files/spec.pdf", "sha256": "0".repeat(64)}],
    });
    assert!(accepts(&manifest, &seeds));
    let mut reused_context = seeds.clone();
    reused_context["resources"]["contexts"][0]["reuse"] =
        seeds["resources"]["blueprints"][1]["reuse"].clone();
    assert!(!accepts(&manifest, &reused_context));

    let context = schema(include_str!(
        "../../../../../contracts/solution-pack-context-v1.schema.json"
    ));
    for fixture in [EU_CONTEXT, PL_CONTEXT] {
        assert!(accepts(&context, &serde_json::from_slice(fixture).unwrap()));
    }
    let mut gated: Value = serde_json::from_slice(PL_CONTEXT).unwrap();
    gated["publication_channel"]["required_rules"] = json!(["rules/name-required"]);
    gated["publication_channel"]["require_valid_record"] = json!(true);
    assert!(accepts(&context, &gated));
    gated["publication_channel"]["required_rules"] = json!(["name-required"]);
    assert!(!accepts(&context, &gated));
    assert!(!accepts(
        &context,
        &json!({"format_version": 1, "code": "eu", "data": {}})
    ));

    let search = schema(include_str!(
        "../../../../../contracts/solution-pack-saved-search-v1.schema.json"
    ));
    let mut fixture: Value = serde_json::from_slice(UNNAMED_SEARCH).unwrap();
    assert!(accepts(&search, &fixture));
    fixture["state"]["sort"]["field"] = json!("a.b.c.d.e");
    assert!(!accepts(&search, &fixture));
    fixture = serde_json::from_slice(UNNAMED_SEARCH).unwrap();
    fixture["state"]["version"] = json!(1);
    assert!(!accepts(&search, &fixture));
    for (browse_by, accepted) in [
        (json!(false), true),
        (json!("model.brand.group"), true),
        (json!(true), false),
        (json!("a.b.c.d"), false),
    ] {
        fixture = serde_json::from_slice(UNNAMED_SEARCH).unwrap();
        fixture["state"]["browseBy"] = browse_by;
        assert_eq!(accepts(&search, &fixture), accepted);
    }
    fixture = serde_json::from_slice(UNNAMED_SEARCH).unwrap();
    fixture["state"]["relationshipFacets"][0]["hierarchyField"] = json!("parent");
    assert!(accepts(&search, &fixture));
    fixture["state"]["relationshipFacets"][0]["ownTree"] = json!(false);
    assert!(!accepts(&search, &fixture));

    let sample = schema(include_str!(
        "../../../../../contracts/solution-pack-sample-data-v1.schema.json"
    ));
    let declaration = json!({
        "format_version": 1,
        "kind": "solution_pack_sample_data",
        "classification": "synthetic",
        "records": [{
            "key": "sample-records/spec",
            "blueprint": "blueprints/document",
            "facts": [{"attribute": "blueprints/document/attributes/summary", "value": "EU", "context": "contexts/eu"}],
            "relationships": [],
            "files": [{
                "attribute": "blueprints/document/attributes/evidence",
                "context": "contexts/eu",
                "files": [{"path": "sample-data/files/spec.pdf", "filename": "spec.pdf", "media_type": "application/pdf"}]
            }]
        }]
    });
    assert!(accepts(&sample, &declaration));
    let mut unsupported = declaration;
    unsupported["records"][0]["files"][0]["files"][0]["media_type"] = json!("image/svg+xml");
    assert!(!accepts(&sample, &unsupported));
}

#[test]
fn publication_channel_required_rules_compare_as_a_set() {
    let channel = |codes: &[&str]| crate::solution_pack_seeds::ExistingPublicationChannel {
        enabled: true,
        required_rule_codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        require_valid_record: false,
    };
    assert!(channel(&["a", "b"]).same_settings(&channel(&["b", "a"])));
    assert!(channel(&["a", "b"]).same_settings(&channel(&["b", "a", "b"])));
    assert!(!channel(&["a", "b"]).same_settings(&channel(&["a"])));
    let mut disabled = channel(&["a"]);
    disabled.enabled = false;
    assert!(!channel(&["a"]).same_settings(&disabled));
}

#[test]
fn saved_search_presence_is_validated_in_the_contract_and_archive() {
    let contract: Value = serde_json::from_str(include_str!(
        "../../../../../contracts/solution-pack-saved-search-v1.schema.json"
    ))
    .unwrap();
    attricat_validation::validate_json_schema_definition(&contract).unwrap();
    for (field, value) in [
        ("name", json!(false)),
        ("name", json!(true)),
        ("name", json!("false")),
        ("name", json!(0)),
        ("categories", json!(false)),
    ] {
        let mut search: Value = serde_json::from_slice(UNNAMED_SEARCH).unwrap();
        search["state"]["attributeFilters"][0] = json!({
            "field":field, "operator":"is_set", "value":value
        });
        assert_eq!(
            attricat_validation::validate_json_schema(&contract, &search)
                .unwrap()
                .is_empty(),
            value.is_boolean()
        );
        let bytes = serde_json::to_vec(&search).unwrap();
        let path = "saved-searches/unnamed.json";
        let (mut manifest, files) = seed_manifest();
        manifest["resources"]["saved_searches"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|resource| resource["path"] == path)
            .unwrap()["sha256"] = json!(digest(&bytes));
        let files = files
            .into_iter()
            .map(|(candidate, content)| {
                (
                    candidate,
                    if candidate == path {
                        bytes.as_slice()
                    } else {
                        content
                    },
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).is_ok(),
            value.is_boolean() && field == "name"
        );
    }
}

#[test]
fn saved_search_state_is_validated_with_physical_codes_while_planning() {
    // A state just under the size limit with logical keys grows past it once
    // its context is mapped to an existing context with a long code.
    let mut search: Value = serde_json::from_slice(UNNAMED_SEARCH).unwrap();
    let base = serde_json::to_vec(&search["state"]).unwrap().len();
    search["state"]["attributeFilters"][0]["value"] =
        json!("x".repeat(attricat_validation::saved_search::MAX_STATE_BYTES - 20 - base));
    let bytes = serde_json::to_vec(&search).unwrap();
    let path = "saved-searches/unnamed.json";
    let (mut manifest, files) = seed_manifest();
    manifest["resources"]["saved_searches"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|resource| resource["path"] == path)
        .unwrap()["sha256"] = json!(digest(&bytes));
    let files = files
        .into_iter()
        .map(|(candidate, content)| {
            if candidate == path {
                (candidate, bytes.as_slice())
            } else {
                (candidate, content)
            }
        })
        .collect::<Vec<_>>();
    let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
    let plan = |context_code: String| {
        build_solution_pack_plan(
            &pack,
            "ecom",
            BlueprintPublication::Publish,
            &seed_workspace(SeedWorkspaceSnapshot {
                existing_contexts: BTreeMap::from([(
                    "contexts/pl".to_owned(),
                    crate::solution_pack_seeds::ExistingContextSnapshot {
                        id: uuid::Uuid::from_u128(7),
                        code: context_code,
                        publication_channel: Some(
                            crate::solution_pack_seeds::ExistingPublicationChannel {
                                enabled: true,
                                required_rule_codes: Vec::new(),
                                require_valid_record: false,
                            },
                        ),
                    },
                )]),
                ..Default::default()
            }),
        )
        .unwrap()
    };
    let short = plan("PL".to_owned());
    assert_eq!(
        action(&short, "saved-searches/unnamed").action,
        PlanActionKind::Create
    );
    let long = plan("P".repeat(100));
    let search = action(&long, "saved-searches/unnamed");
    assert_eq!(
        (search.action, search.reason_code),
        (PlanActionKind::Blocked, "saved_search_state_invalid")
    );
    assert_eq!(
        search.summary["invalid_state_reason"],
        "search state exceeds 32 KiB"
    );
    assert!(search.normalized_payload.is_none());
    assert!(!long.ready);
}

#[test]
fn workflow_triggers_name_blueprints_by_their_planned_codes() {
    let source = std::str::from_utf8(REVIEW_WORKFLOW).unwrap().replace(
        "  - type: manual\n",
        "  - event_type: record.updated.v1\n    blueprints: [product, category]\n",
    );
    let path = "workflows/mark-reviewed.yaml";
    let plan_with = |category_required: bool| {
        let (mut manifest, mut files) = seed_manifest();
        manifest["resources"]["workflows"][0]["sha256"] = json!(digest(source.as_bytes()));
        for blueprint in manifest["resources"]["blueprints"].as_array_mut().unwrap() {
            if blueprint["key"] == "blueprints/category" {
                blueprint["required"] = json!(category_required);
            }
        }
        files.retain(|(candidate, _)| *candidate != path);
        files.push((path, source.as_bytes()));
        let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files)).unwrap();
        build_solution_pack_plan(
            &pack,
            "ecom",
            BlueprintPublication::Publish,
            &seed_workspace(SeedWorkspaceSnapshot::default()),
        )
        .unwrap()
    };
    let plan = plan_with(true);
    let payload = action(&plan, "workflows/mark-reviewed")
        .normalized_payload
        .as_ref()
        .unwrap();
    let compiled = attricat_workflow::compile(payload["definition"].as_str().unwrap()).unwrap();
    let attricat_workflow::Trigger::Event { blueprints, .. } = &compiled.triggers[0] else {
        panic!("expected an event trigger");
    };
    assert_eq!(blueprints, &["ecom_product", "ecom_category"]);

    // The workspace refuses a trigger naming a blueprint it does not have.
    let plan = plan_with(false);
    let workflow = action(&plan, "workflows/mark-reviewed");
    assert_eq!(
        (workflow.action, workflow.reason_code),
        (PlanActionKind::Blocked, "dependency_not_creatable")
    );
}

#[test]
fn saved_search_filters_may_reach_back_through_linking_blueprints() {
    // Categories link to products through `products`, so on products
    // `category.name` reaches back through the categories listing them.
    let state = |filter: &str| {
        let mut search: Value = serde_json::from_slice(UNNAMED_SEARCH).unwrap();
        search["state"]["attributeFilters"] =
            json!([{"field": filter, "operator": "eq", "value": "Shoes"}]);
        search["state"]["relationshipFacets"] =
            json!([{"field": "category.products", "targetBlueprint": "blueprints/product"}]);
        serde_json::to_vec(&search).unwrap()
    };
    let plan_with = |bytes: Vec<u8>| {
        let path = "saved-searches/unnamed.json";
        let (mut manifest, files) = seed_manifest();
        manifest["resources"]["saved_searches"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|resource| resource["path"] == path)
            .unwrap()["sha256"] = json!(digest(&bytes));
        let files = files
            .into_iter()
            .map(|(candidate, content)| {
                if candidate == path {
                    (candidate, bytes.as_slice())
                } else {
                    (candidate, content)
                }
            })
            .collect::<Vec<_>>();
        let pack = ValidatedSolutionPack::from_tar_zst(&archive(&manifest, &files))
            .map_err(|error| format!("{error:?}"))?;
        let plan = build_solution_pack_plan(
            &pack,
            "ecom",
            BlueprintPublication::Publish,
            &seed_workspace(SeedWorkspaceSnapshot::default()),
        )
        .unwrap();
        let search = action(&plan, "saved-searches/unnamed");
        assert_eq!(search.action, PlanActionKind::Create);
        Ok::<_, String>(search.normalized_payload.as_ref().unwrap()["state"].clone())
    };
    // The linking blueprint is named by the code the plan gives it.
    let planned = plan_with(state("category.name")).unwrap();
    assert_eq!(
        planned["attributeFilters"][0]["field"],
        "ecom_category.name"
    );
    assert_eq!(
        planned["relationshipFacets"][0]["field"],
        "ecom_category.products"
    );
    // A path through the blueprint's own relationship names no blueprint.
    let planned = plan_with(state("categories.name")).unwrap();
    assert_eq!(planned["attributeFilters"][0]["field"], "categories.name");
    // The blueprint's own relationship still comes first.
    let refused = plan_with(state("categories.missing")).unwrap_err();
    assert!(refused.contains("unknown attribute 'missing'"), "{refused}");
}
