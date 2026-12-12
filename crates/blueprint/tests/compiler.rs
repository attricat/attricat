use attricat_blueprint::{
    BlueprintError, BrowseBy, DataTab, EffectiveAttribute, LinkedCreateAction, MAX_GRID_COLUMNS,
    MAX_LINKED_CREATE_ACTIONS, MAX_VIEW_EXTENSIONS, RecordTabs, ResolvedInclude, ViewDefinition,
    compile, parse, raw_hash,
};
use attricat_domain::attribute_options::Cardinality;
use attricat_domain::attribute_options::ContextEditable;
use attricat_domain::attribute_options::ContextFallback;
use attricat_domain::value_type::ValueType;

#[test]
fn compiles_only_explicitly_selected_mixin_attributes_in_local_order() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
record_schema: '{"type":"object","required":["meta_title"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
includes:
  - alias: seo
    code: seo
    version: 2
attributes:
  - code: title
    value_type: string
    tags: [display]
  - code: meta_title
    from: seo.meta_title
"#;
    let definition = parse(source).unwrap();
    let compiled = compile(
        definition,
        &[ResolvedInclude {
            alias: "seo".to_owned(),
            code: "seo".to_owned(),
            version: 2,
            attributes: vec![
                EffectiveAttribute {
                    code: "meta_title".to_owned(),
                    name: Some("SEO title".to_owned()),
                    value_type: ValueType::String,
                    value_schema: None,
                    extension_type: None,
                    default_value: None,
                    default_from: None,
                    file_policy: None,
                    target_blueprint: None,
                    target_blueprints: vec![],
                    cardinality: None,
                    target_cardinality: None,
                    hierarchy: None,
                    tags: vec![],
                    context_fallback: ContextFallback::Default,
                    context_editable: ContextEditable::All,
                    readonly: false,
                    lock_when_referenced: false,
                    owned_records: None,
                    generated: None,
                    balance: None,
                    target_scope: None,
                    picker_filter: Vec::new(),
                    position: 0,
                },
                EffectiveAttribute {
                    code: "meta_description".to_owned(),
                    name: None,
                    value_type: ValueType::String,
                    value_schema: None,
                    extension_type: None,
                    default_value: None,
                    default_from: None,
                    file_policy: None,
                    target_blueprint: None,
                    target_blueprints: vec![],
                    cardinality: None,
                    target_cardinality: None,
                    hierarchy: None,
                    tags: vec![],
                    context_fallback: ContextFallback::Default,
                    context_editable: ContextEditable::All,
                    readonly: false,
                    lock_when_referenced: false,
                    owned_records: None,
                    generated: None,
                    balance: None,
                    target_scope: None,
                    picker_filter: Vec::new(),
                    position: 1,
                },
            ],
        }],
        source,
    )
    .unwrap();

    assert_eq!(compiled.attributes.len(), 2);
    assert_eq!(compiled.attributes[0].code, "title");
    assert_eq!(compiled.attributes[0].name, None);
    assert_eq!(
        compiled.attributes[0].context_fallback,
        ContextFallback::Default
    );
    assert_eq!(
        compiled.attributes[0].context_editable,
        ContextEditable::All
    );
    assert_eq!(compiled.attributes[0].position, 0);
    assert_eq!(compiled.attributes[1].code, "meta_title");
    assert_eq!(compiled.attributes[1].name.as_deref(), Some("SEO title"));
    assert_eq!(compiled.attributes[1].position, 1);
    assert_eq!(compiled.raw_definition_hash, raw_hash(source));
}

#[test]
fn compiles_optional_attribute_names() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [product_family]
attributes:
  - code: product_family
    name: Family
    value_type: string
  - code: rating
    name: Rating
    extension_type: 'acme:stars@^1'
  - code: sku
    value_type: string
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    let names: Vec<_> = compiled
        .attributes
        .iter()
        .map(|attribute| attribute.name.as_deref())
        .collect();
    assert_eq!(names, [Some("Family"), Some("Rating"), None]);
}

#[test]
fn rejects_blank_attribute_names() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
attributes:
  - code: title
    name: '  '
    value_type: string
"#;
    assert!(matches!(
        parse(source),
        Err(BlueprintError::EmptyField("attribute name"))
    ));
}

#[test]
fn rejects_names_on_selected_attributes() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
includes:
  - alias: seo
    code: seo
    version: 1
attributes:
  - code: meta_title
    name: Title
    from: seo.meta_title
"#;
    assert!(matches!(
        parse(source),
        Err(BlueprintError::InvalidAttributeDeclaration(code)) if code == "meta_title"
    ));
}

#[test]
fn parses_blueprint_and_attribute_descriptions() {
    let source = r#"
format_version: 1
code: category
name: Category
description: 'Product groupings, such as Basic tools'
kind: record
attributes:
  - code: title
    description: The category name shown to shoppers
    value_type: string
"#;
    let definition = parse(source).unwrap();
    assert_eq!(
        definition.description.as_deref(),
        Some("Product groupings, such as Basic tools")
    );
    let attricat_blueprint::AttributeDeclaration::Local(title) = &definition.attributes[0] else {
        panic!("title is a local attribute");
    };
    assert_eq!(
        title.description.as_deref(),
        Some("The category name shown to shoppers")
    );
    assert!(
        attricat_blueprint::lexicon_texts(&definition)
            .iter()
            .any(|text| text.location == "attribute 'title' description")
    );
}

#[test]
fn rejects_blank_long_and_selected_descriptions() {
    let with = |description: &str| {
        format!(
            "format_version: 1\ncode: product\nname: Product\nkind: record\nattributes:\n  - code: title\n    description: '{description}'\n    value_type: string\n"
        )
    };
    assert!(matches!(
        parse(&with("  ")),
        Err(BlueprintError::EmptyField("attribute description"))
    ));
    assert!(matches!(
        parse(&with(&"x".repeat(501))),
        Err(BlueprintError::FieldTooLong {
            field: "attribute description",
            max: 500
        })
    ));
    let selected = r#"
format_version: 1
code: product
name: Product
kind: record
includes:
  - alias: seo
    code: seo
    version: 1
attributes:
  - code: meta_title
    description: Search title
    from: seo.meta_title
"#;
    assert!(matches!(
        parse(selected),
        Err(BlueprintError::InvalidAttributeDeclaration(code)) if code == "meta_title"
    ));
}

#[test]
fn compiles_scalar_attribute_default_values() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    default_value: Untitled
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.attributes[0].default_value,
        Some(serde_json::json!("Untitled"))
    );
}

#[test]
fn rejects_default_values_on_non_scalar_attributes() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
attributes:
  - code: related
    value_type: relationship
    default_value: '00000000-0000-0000-0000-000000000000'
"#;
    assert!(matches!(
        parse(source),
        Err(BlueprintError::DefaultValueOnNonScalarAttribute { .. })
    ));
}

#[test]
fn supports_context_fallback_on_all_attribute_types() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    context_fallback: none
  - code: related
    value_type: relationship
    context_fallback: none
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert!(
        compiled
            .attributes
            .iter()
            .all(|attribute| attribute.context_fallback == ContextFallback::None)
    );
}

#[test]
fn supports_readonly_attributes() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: stock
    value_type: integer
    readonly: true
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert!(!compiled.attributes[0].readonly);
    assert!(compiled.attributes[1].readonly);
}

#[test]
fn compiles_lock_when_referenced_locally_and_on_mixin_selections() {
    let mixin = r#"
format_version: 1
code: identity
name: Identity
kind: mixin
attributes:
  - code: sku
    value_type: string
    lock_when_referenced: true
  - code: ean
    value_type: string
"#;
    let mixin = compile(parse(mixin).unwrap(), &[], mixin).unwrap();
    assert!(mixin.attributes[0].lock_when_referenced);
    assert!(!mixin.attributes[1].lock_when_referenced);
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
includes:
  - alias: identity
    code: identity
    version: 1
attributes:
  - code: title
    value_type: string
  - code: unit
    value_type: string
    lock_when_referenced: true
  - code: sku
    from: identity.sku
  - code: ean
    from: identity.ean
    lock_when_referenced: true
"#;
    let compiled = compile(
        parse(source).unwrap(),
        &[ResolvedInclude {
            alias: "identity".to_owned(),
            code: "identity".to_owned(),
            version: 1,
            attributes: mixin.attributes,
        }],
        source,
    )
    .unwrap();
    let locked: Vec<_> = compiled
        .attributes
        .iter()
        .filter(|attribute| attribute.lock_when_referenced)
        .map(|attribute| attribute.code.as_str())
        .collect();
    assert_eq!(locked, ["unit", "sku", "ean"]);
}

#[test]
fn supports_default_only_context_editing() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: stock
    value_type: integer
    context_editable: default
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.attributes[0].context_editable,
        ContextEditable::All
    );
    assert_eq!(
        compiled.attributes[1].context_editable,
        ContextEditable::Default
    );
}

#[test]
fn rejects_unknown_fields_and_invalid_selections() {
    let unknown_field = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
    unexpected: true
attributes:
  - code: title
    value_type: string
"#;
    assert!(parse(unknown_field).is_err());

    let invalid_selection = r#"
format_version: 1
code: product
name: Product
kind: record
attributes:
  - code: title
    from: seo.meta_title
"#;
    assert!(parse(invalid_selection).is_err());
}

#[test]
fn validates_reference_codes_with_the_shared_character_set() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#;
    for replacement in ["product-name", "product_name"] {
        assert!(parse(&source.replacen("product", replacement, 1)).is_ok());
    }
    for replacement in ["product name", "product.name", "produit-été", ""] {
        assert!(parse(&source.replacen("product", replacement, 1)).is_err());
    }
    for replacement in ["page-title", "page_title"] {
        assert!(parse(&source.replace("code: title", &format!("code: '{replacement}'"))).is_ok());
    }
    for replacement in ["page title", "page.title", "page.titlé", ""] {
        assert!(parse(&source.replace("code: title", &format!("code: '{replacement}'"))).is_err());
    }
}

#[test]
fn validates_include_aliases_with_the_shared_character_set() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
includes:
  - alias: seo-metadata
    code: seo
    version: 1
attributes:
  - code: meta_title
    from: seo-metadata.meta_title
"#;
    assert!(parse(source).is_ok());
    for alias in ["seo metadata", "seo.metadata", "seo-métadata", ""] {
        assert!(parse(&source.replace("seo-metadata", alias)).is_err());
    }
}

#[test]
fn compiles_relationship_target_blueprint() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: categories
    value_type: relationship
    target_blueprint: category
  - code: name
    value_type: string
    tags: [searchable]
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.attributes[0].target_blueprint.as_deref(),
        Some("category")
    );

    let invalid = source.replace("value_type: relationship", "value_type: string");
    assert!(parse(&invalid).is_err());
}

#[test]
fn requires_valid_dropdown_option_view_and_preserves_generic_tags() {
    let missing_display = r#"
format_version: 1
code: product
name: Product
kind: record
attributes:
  - code: title
    value_type: string
"#;
    assert!(compile(parse(missing_display).unwrap(), &[], missing_display).is_err());

    let source = missing_display.replace(
        "value_type: string",
        "value_type: string\n    tags: [searchable]\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]",
    );
    let compiled = compile(parse(&source).unwrap(), &[], &source).unwrap();
    assert_eq!(compiled.attributes[0].tags, ["searchable"]);
    assert!(matches!(
        compiled.views["dropdown_option"],
        ViewDefinition::DropdownOption { ref separator, .. } if separator == " · "
    ));

    let relationship_display = source.replace("fields: [title]", "fields: [unknown]");
    assert!(
        compile(
            parse(&relationship_display).unwrap(),
            &[],
            &relationship_display
        )
        .is_err()
    );

    let empty_fields = source.replace("fields: [title]", "fields: []");
    assert!(compile(parse(&empty_fields).unwrap(), &[], &empty_fields).is_err());

    let duplicate_fields = source.replace("fields: [title]", "fields: [title, title]");
    assert!(compile(parse(&duplicate_fields).unwrap(), &[], &duplicate_fields).is_err());
}

#[test]
fn compiles_optional_recursive_views_with_component_references() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    children:
      - {type: heading, text: Product}
      - type: section
        children:
          - type: grid
            children:
              - type: field
                field: title
                component: {id: attricat.field_display, version: 1}
          - type: tabs
            tabs:
              - label: Details
                children:
                  - {type: text, text: Information}
          - type: accordion
            sections:
              - label: Related
                children:
                  - {type: relationship_list, field: categories}
          - {type: divider}
  index:
    type: table
    columns:
      - {field: title}
attributes:
  - code: title
    value_type: string
  - code: categories
    value_type: relationship
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(compiled.views.len(), 3);
    assert_eq!(
        compiled.views["detail"],
        parse(source).unwrap().views["detail"]
    );
}

#[test]
fn compiles_incoming_relationship_lists() {
    let source = r#"
format_version: 1
code: category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  detail:
    type: stack
    children:
      - type: incoming_relationship_list
        label: Products in this category
        page_size: 10
        relationships:
          - {source_blueprint: product, field: categories}
        component:
          id: attricat.incoming_relationship_list_display
          version: 1
attributes:
  - code: name
    value_type: string
"#;
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());

    for invalid in [
        source.replace("page_size: 10", "page_size: 0"),
        source.replace("label: Products in this category", "label: ' '"),
        source.replace("  detail:\n", "  edit:\n"),
        source.replace(
            "relationships:\n          - {source_blueprint: product, field: categories}",
            "relationships: []",
        ),
    ] {
        assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());
    }

    // A table lists one relationship's records, editable or not.
    let table = source.replace(
        "page_size: 10",
        "page_size: 10\n        display: table\n        editable: true\n        columns: [name, price]",
    );
    let compiled = compile(parse(&table).unwrap(), &[], &table).unwrap();
    let detail = serde_json::to_value(&compiled.views["detail"]).unwrap();
    assert_eq!(detail["children"][0]["display"], "table");
    assert_eq!(detail["children"][0]["editable"], true);
    assert_eq!(
        detail["children"][0]["columns"],
        serde_json::json!(["name", "price"])
    );
    // Links are the default and serialize as before.
    let links = serde_json::to_value(
        &compile(parse(source).unwrap(), &[], source).unwrap().views["detail"],
    )
    .unwrap();
    assert!(links["children"][0].get("display").is_none());
    assert!(links["children"][0].get("editable").is_none());
    assert!(links["children"][0].get("create").is_none());
    assert!(
        links["children"][0]["relationships"][0]
            .get("create")
            .is_none()
    );

    // Links may leave out their New buttons, for the list or a relationship.
    let no_create = source.replace("page_size: 10", "page_size: 10\n        create: false");
    let compiled = compile(parse(&no_create).unwrap(), &[], &no_create).unwrap();
    let detail = serde_json::to_value(&compiled.views["detail"]).unwrap();
    assert_eq!(detail["children"][0]["create"], false);
    let one_no_create = source.replace("field: categories}", "field: categories, create: false}");
    let compiled = compile(parse(&one_no_create).unwrap(), &[], &one_no_create).unwrap();
    let detail = serde_json::to_value(&compiled.views["detail"]).unwrap();
    assert_eq!(detail["children"][0]["relationships"][0]["create"], false);
    for (invalid, expected) in [
        (
            table.replace(
                "          - {source_blueprint: product, field: categories}",
                "          - {source_blueprint: product, field: categories}\n          - {source_blueprint: offer, field: category}",
            ),
            "exactly one relationship",
        ),
        (source.replace("page_size: 10", "page_size: 10\n        editable: true"), "need display: table"),
        (table.replace("display: table", "display: table\n        create: false"), "create needs display: links"),
        (
            table.replace("field: categories}", "field: categories, create: false}"),
            "create needs display: links",
        ),
    ] {
        let error = compile(parse(&invalid).unwrap(), &[], &invalid).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn rejects_invalid_view_fields_and_component_references() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - {field: title}
      - {field: categories}
attributes:
  - code: title
    value_type: string
  - code: categories
    value_type: relationship
"#;
    // A relationship column lists the linked records' labels.
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());

    for invalid in [
        source.replace(
            "    type: table\n",
            "    type: table\n    component: {id: attricat.bad-id, version: 1}\n",
        ),
        source.replace(
            "    type: table\n",
            "    type: table\n    component: {id: attricat.table, version: 0}\n",
        ),
        source.replace("{field: categories}", "{field: missing}"),
        source.replace(
            "  table:\n    type: table\n    columns:\n      - {field: title}\n      - {field: categories}\n",
            "  detail:\n    type: stack\n    children:\n      - type: relationship_list\n        field: title\n",
        ),
    ] {
        assert_ne!(invalid, source);
        assert!(
            compile(parse(&invalid).unwrap(), &[], &invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn validates_component_manifest_applicability() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    children:
      - type: field
        field: title
        component: {id: attricat.field_display, version: 1}
attributes:
  - code: title
    value_type: string
"#;
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());

    for invalid in [
        source.replace("  detail:\n", "  edit:\n"),
        source.replace("attricat.field_display", "attricat.table_display"),
        source.replace("version: 1}", "version: 2}"),
        source.replace(
            "version: 1}",
            "version: 1, props: {label: Title}}",
        ),
        source.replace(
            "    children:\n      - type: field\n        field: title\n        component: {id: attricat.field_display, version: 1}",
            "    component: {id: attricat.field_display, version: 1}\n    children: []",
        ),
    ] {
        assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());
    }
}

#[test]
fn validates_phone_components() {
    let source = r#"
format_version: 1
code: contact
name: Contact
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [phone]
  detail:
    type: stack
    children:
      - type: field
        field: phone
        component: {id: attricat.phone_display, version: 1}
  table:
    type: table
    columns:
      - field: phone
        renderer: {id: attricat.phone_display, version: 1}
attributes:
  - code: phone
    value_type: string
"#;
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());
    for invalid in [
        source.replace("value_type: string", "value_type: integer"),
        source.replace("attricat.phone_display", "attricat.phone_edit"),
        source.replace("version: 1}", "version: 2}"),
        source.replace("version: 1}", "version: 1, props: {region: PL}}"),
    ] {
        assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());
    }
}

#[test]
fn validates_url_components() {
    let source = r#"
format_version: 1
code: website
name: Website
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [url]
  detail:
    type: stack
    children:
      - type: field
        field: url
        component: {id: attricat.url_display, version: 1}
  table:
    type: table
    columns:
      - field: url
        renderer: {id: attricat.url_display, version: 1}
attributes:
  - code: url
    value_type: string
"#;
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());
    for invalid in [
        source.replace("value_type: string", "value_type: number"),
        source.replace("attricat.url_display", "attricat.url_edit"),
        source.replace("version: 1}", "version: 2}"),
        source.replace("version: 1}", "version: 1, props: {unsafe: true}}"),
    ] {
        assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());
    }
}

#[test]
fn validates_color_components() {
    let source = r#"
format_version: 1
code: color
name: Color
kind: record
attributes:
  - code: hex
    value_type: string
views:
  dropdown_option:
    type: dropdown_option
    fields: [hex]
  detail:
    type: stack
    children:
      - type: field
        field: hex
        component: {id: attricat.color_display, version: 1}
  table:
    type: table
    columns:
      - field: hex
        renderer: {id: attricat.color_display, version: 1}
"#;
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());
    for invalid in [
        source.replace("value_type: string", "value_type: number"),
        source.replace("attricat.color_display", "attricat.color_edit"),
        source.replace("version: 1}", "version: 2}"),
        source.replace("version: 1}", "version: 1, props: {alpha: true}}"),
        source.replace("type: field", "type: relationship_list"),
    ] {
        assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());
    }
}

#[test]
fn validates_star_rating_components() {
    let source = r#"
format_version: 1
code: review
name: Review
kind: record
attributes:
  - code: score
    value_type: integer
views:
  dropdown_option:
    type: dropdown_option
    fields: [score]
  detail:
    type: stack
    children:
      - type: field
        field: score
        component: {id: attricat.star_rating_display, version: 1}
  table:
    type: table
    columns:
      - field: score
        renderer: {id: attricat.star_rating_display, version: 1}
"#;
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());
    for invalid in [
        source.replace("value_type: integer", "value_type: number"),
        source.replace("value_type: integer", "value_type: string"),
        source.replace("attricat.star_rating_display", "attricat.star_rating_edit"),
        source.replace("version: 1}", "version: 2}"),
        source.replace("version: 1}", "version: 1, props: {max: 5}}"),
    ] {
        assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());
    }
}

#[test]
fn compiles_json_schema_contracts() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
record_schema: '{"type":"object","required":["price"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
    value_schema: '{"type":"number","minimum":0}'
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(compiled.record_schema.unwrap()["required"][0], "price");
    assert_eq!(
        compiled.attributes[1].value_schema.as_ref().unwrap()["minimum"],
        0
    );
}

#[test]
fn rejects_record_schema_references_to_unknown_attributes() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
record_schema: '__SCHEMA__'
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#;

    for (schema, keyword) in [
        (r#"{"type":"object","required":["unknown"]}"#, "required"),
        (
            r#"{"type":"object","properties":{"unknown":{"type":"string"}}}"#,
            "properties",
        ),
        (
            r#"{"type":"object","dependentRequired":{"title":["unknown"]}}"#,
            "dependentRequired",
        ),
        (
            r#"{"type":"object","dependentSchemas":{"unknown":{"type":"object"}}}"#,
            "dependentSchemas",
        ),
    ] {
        let blueprint = source.replace("__SCHEMA__", schema);
        let error = compile(parse(&blueprint).unwrap(), &[], &blueprint).unwrap_err();
        assert!(matches!(
            error,
            BlueprintError::RecordSchemaUnknownAttribute {
                keyword: actual_keyword,
                attribute,
            } if actual_keyword == keyword && attribute == "unknown"
        ));
    }
}

#[test]
fn allows_nested_record_schema_value_properties() {
    let source = r#"
format_version: 1
code: schedule
name: Schedule
kind: record
record_schema: '{"type":"object","properties":{"cutoff":{"type":"object","required":["time"],"properties":{"time":{"type":"string"}}}}}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: cutoff
    value_type: time
"#;

    assert!(compile(parse(source).unwrap(), &[], source).is_ok());
}

#[test]
fn rejects_invalid_json_schema_contracts() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
"#;
    for invalid in [
        source.replace(
            "value_type: string",
            "value_type: string\nvalue_schema: not json",
        ),
        source.replace(
            "kind: record",
            "kind: mixin\nrecord_schema: '{\"type\":\"object\"}'",
        ),
        source.replace(
            "value_type: string",
            "value_type: relationship\nvalue_schema: '{\"type\":\"array\"}'",
        ),
    ] {
        assert!(parse(&invalid).is_err());
    }
}

#[test]
fn validates_record_heading_stack_component() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    component: {id: attricat.record_heading, version: 1}
    children:
      - {type: field, field: title}
      - {type: text, text: SKU}
      - {type: field, field: sku}
attributes:
  - code: title
    value_type: string
  - code: sku
    value_type: string
  - code: category
    value_type: relationship
"#;
    assert!(compile(parse(source).unwrap(), &[], source).is_ok());

    for invalid in [
        source.replace("  detail:\n", "  edit:\n"),
        source.replace(
            "component: {id: attricat.record_heading, version: 1}",
            "component: {id: attricat.field_display, version: 1}",
        ),
        source.replace("{type: field, field: title}", "{type: text, text: Product}"),
        source.replace("field: title", "field: category"),
        source.replace(
            "{type: text, text: SKU}",
            "{type: relationship_list, field: category}",
        ),
        source.replace("{type: text, text: SKU}", "{type: grid, children: []}"),
    ] {
        assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());
    }
}

#[test]
fn validates_self_referential_hierarchy_component() {
    let source = r#"
format_version: 1
code: category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    children:
      - type: relationship_list
        field: parent
        component: {id: attricat.relationship_hierarchy, version: 1}
attributes:
  - code: title
    value_type: string
  - code: parent
    value_type: relationship
    target_blueprint: category
"#;
    compile(parse(source).unwrap(), &[], source).unwrap();

    let invalid = source.replace("target_blueprint: category", "target_blueprint: product");
    assert!(compile(parse(&invalid).unwrap(), &[], &invalid).is_err());

    let blank_parent_field =
        invalid.replace("version: 1}", "version: 1, props: {parent_field: ''}}");
    assert!(
        compile(
            parse(&blank_parent_field).unwrap(),
            &[],
            &blank_parent_field
        )
        .is_err()
    );
}

#[test]
fn rejects_empty_legacy_table_fields() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns: []
attributes:
  - code: title
    value_type: string
"#;
    assert!(matches!(
        compile(parse(source).unwrap(), &[], source),
        Err(BlueprintError::EmptyTableColumns)
    ));
}

#[test]
fn detail_and_table_views_list_extensions_in_order() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    extensions: [acme.stock/recalculate, acme.invoices/issue]
  table:
    type: table
    extensions: [acme.stock/bulk_recalculate]
attributes:
  - code: title
    value_type: string
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    // A detail stack without children and a table without columns only
    // place extensions; the record page and Explorer keep their defaults.
    assert_eq!(
        compiled.views["detail"].extensions(),
        ["acme.stock/recalculate", "acme.invoices/issue"]
    );
    assert_eq!(
        compiled.views["table"].extensions(),
        ["acme.stock/bulk_recalculate"]
    );

    let many = (0..=MAX_VIEW_EXTENSIONS)
        .map(|index| format!("acme.x/a{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    for invalid in [
        source.replace("kind: record", "kind: mixin"),
        source.replace("acme.invoices/issue", "acme.invoices:issue"),
        source.replace("acme.invoices/issue", "acme.invoices/"),
        source.replace("acme.invoices/issue", "acme.stock/recalculate"),
        source.replace(
            "    type: table
    extensions",
            "    type: stack
    extensions",
        ),
        source.replace(
            "  table:
    type: table
",
            "  page_title:
    type: page_title
    fields: [title]
  explorer_actions:
    type: table
",
        ),
        source.replace("[acme.stock/bulk_recalculate]", &format!("[{many}]")),
    ] {
        let result = parse(&invalid).and_then(|definition| compile(definition, &[], &invalid));
        assert!(
            matches!(result, Err(BlueprintError::InvalidViewExtensions(_))),
            "{invalid}: {result:?}"
        );
    }

    // A view without extensions keeps its old requirements.
    let bare = source.replace(
        "    extensions: [acme.stock/bulk_recalculate]
",
        "",
    );
    assert!(matches!(
        compile(parse(&bare).unwrap(), &[], &bare),
        Err(BlueprintError::EmptyTableColumns)
    ));
}

#[test]
fn detail_record_tabs_open_on_a_listed_extension_tab() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  detail:
    type: stack
    extensions: [acme.stock/history, acme.stock/recalculate]
    record_tabs:
      default: acme.stock/history
      data: hidden
      label: "{{stock}}"
attributes:
  - code: title
    value_type: string
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.views["detail"].record_tabs(),
        Some(&RecordTabs {
            default: Some("acme.stock/history".to_owned()),
            data: DataTab::Hidden,
            label: Some("{{stock}}".to_owned()),
        })
    );
    // Data stays shown unless the view hides it, and is stored that way.
    let shown = source.replace("      data: hidden\n", "");
    let compiled = compile(parse(&shown).unwrap(), &[], &shown).unwrap();
    let tabs = compiled.views["detail"].record_tabs().unwrap();
    assert_eq!(tabs.data, DataTab::Shown);
    assert!(
        serde_json::to_value(tabs).unwrap().get("data").is_none(),
        "shown is the default"
    );

    for invalid in [
        // The default tab must be one the view places.
        source.replace("default: acme.stock/history", "default: acme.other/history"),
        // Hiding the data needs a tab that replaces it.
        source.replace("      default: acme.stock/history\n", ""),
        // Only the detail view of a record arranges record tabs.
        source.replace(
            "    extensions: [acme.stock/history, acme.stock/recalculate]\n",
            "",
        ),
        source.replace("  detail:", "  summary:"),
    ] {
        let result = parse(&invalid).and_then(|definition| compile(definition, &[], &invalid));
        assert!(
            matches!(result, Err(BlueprintError::InvalidViewExtensions(_))),
            "{invalid}: {result:?}"
        );
    }
}

#[test]
fn explorer_view_browse_by_requires_a_relationship_or_single_target_path() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  explorer:
    type: explorer
    browse_by: categories
attributes:
  - code: title
    value_type: string
  - code: categories
    value_type: relationship
    target_blueprint: category
  - code: related
    value_type: relationship
    target_blueprints: [category, brand]
  - code: model
    value_type: relationship
    target_blueprint: model
    cardinality: one
  - code: tags
    value_type: relationship
    target_blueprint: tag
    cardinality: many
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.views.get("explorer"),
        Some(&ViewDefinition::Explorer {
            browse_by: Some(BrowseBy::Field("categories".to_owned())),
            listed: None
        })
    );
    let hidden = source.replace("browse_by: categories", "browse_by: false");
    assert_eq!(
        compile(parse(&hidden).unwrap(), &[], &hidden)
            .unwrap()
            .views
            .get("explorer"),
        Some(&ViewDefinition::Explorer {
            browse_by: Some(BrowseBy::Hidden(false)),
            listed: None
        })
    );

    let unlisted = source.replace("browse_by: categories", "listed: false");
    assert_eq!(
        compile(parse(&unlisted).unwrap(), &[], &unlisted)
            .unwrap()
            .views
            .get("explorer"),
        Some(&ViewDefinition::Explorer {
            browse_by: None,
            listed: Some(false)
        })
    );
    let not_boolean = source.replace("browse_by: categories", "listed: sometimes");
    assert!(parse(&not_boolean).is_err());

    // Later hops resolve against published targets when the blueprint is saved.
    // A single field may link to several blueprints, listed together.
    for path in ["model.brand", "model.brand.group", "tags", "related"] {
        let valid = source.replace("browse_by: categories", &format!("browse_by: '{path}'"));
        assert_eq!(
            compile(parse(&valid).unwrap(), &[], &valid)
                .unwrap()
                .views
                .get("explorer"),
            Some(&ViewDefinition::Explorer {
                browse_by: Some(BrowseBy::Field(path.to_owned())),
                listed: None
            })
        );
    }

    for (invalid, error) in [
        (
            source.replace("browse_by: categories", "browse_by: title"),
            "title",
        ),
        // A path's hops must hold one value each.
        (
            source.replace("browse_by: categories", "browse_by: tags.parent"),
            "tags.parent",
        ),
        (
            source.replace("browse_by: categories", "browse_by: title.brand"),
            "title.brand",
        ),
        (
            source.replace(
                "browse_by: categories",
                "browse_by: model.brand.group.parent",
            ),
            "model.brand.group.parent",
        ),
        (
            source.replace("browse_by: categories", "browse_by: model..brand"),
            "model..brand",
        ),
        // A path can't continue past a relationship to several blueprints.
        (
            source.replace("browse_by: categories", "browse_by: related.parent"),
            "related.parent",
        ),
        (
            source.replace("browse_by: categories", "browse_by: missing"),
            "missing",
        ),
        (
            source.replace("browse_by: categories", "browse_by: true"),
            "true",
        ),
    ] {
        assert!(matches!(
            compile(parse(&invalid).unwrap(), &[], &invalid),
            Err(BlueprintError::InvalidBrowseByField(field)) if field == error
        ));
    }
    let renamed = source.replace("  explorer:\n", "  browse:\n");
    assert!(matches!(
        compile(parse(&renamed).unwrap(), &[], &renamed),
        Err(BlueprintError::InvalidExplorerView)
    ));
}

#[test]
fn page_title_view_joins_scalar_fields_on_record_blueprints() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title, sku]
  page_title:
    type: page_title
    fields: [title]
attributes:
  - code: title
    value_type: string
  - code: sku
    value_type: string
  - code: category
    value_type: relationship
    target_blueprint: category
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.views.get("page_title"),
        Some(&ViewDefinition::PageTitle {
            fields: vec!["title".to_owned()],
            separator: " · ".to_owned(),
        })
    );

    let empty = source.replace("fields: [title]", "fields: []");
    assert!(matches!(
        compile(parse(&empty).unwrap(), &[], &empty),
        Err(BlueprintError::EmptyPageTitleFields)
    ));
    let duplicate = source.replace("fields: [title]", "fields: [title, title]");
    assert!(matches!(
        compile(parse(&duplicate).unwrap(), &[], &duplicate),
        Err(BlueprintError::DuplicatePageTitleField(field)) if field == "title"
    ));
    let relationship = source.replace("fields: [title]", "fields: [category]");
    assert!(matches!(
        compile(parse(&relationship).unwrap(), &[], &relationship),
        Err(BlueprintError::NonScalarViewField { field, .. }) if field == "category"
    ));
    let renamed = source.replace("  page_title:\n", "  heading:\n");
    assert!(matches!(
        compile(parse(&renamed).unwrap(), &[], &renamed),
        Err(BlueprintError::InvalidPageTitleView)
    ));
    let mixin = source.replace("kind: record", "kind: mixin").replace(
        "  dropdown_option:\n    type: dropdown_option\n    fields: [title, sku]\n",
        "",
    );
    assert!(matches!(
        compile(parse(&mixin).unwrap(), &[], &mixin),
        Err(BlueprintError::InvalidPageTitleView)
    ));
}

#[test]
fn table_columns_resolve_relationship_paths_and_reject_invalid_ones() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - field: title
        label: Title
        renderer: {id: attricat.table_display, version: 1}
      - {field: category.name}
attributes:
  - code: title
    value_type: string
  - code: category
    value_type: relationship
    target_blueprint: category
    cardinality: one
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(compiled.attributes[1].cardinality, Some(Cardinality::One));
    assert_eq!(
        compiled.attributes[1].target_cardinality,
        Some(Cardinality::Many)
    );
    let legacy = compile(
        parse(&source.replace("cardinality: one", "cardinality: one_to_one")).unwrap(),
        &[],
        source,
    )
    .unwrap();
    assert_eq!(legacy.attributes[1].cardinality, Some(Cardinality::One));
    assert_eq!(
        legacy.attributes[1].target_cardinality,
        Some(Cardinality::One)
    );
    assert!(
        compile(
            parse(&source.replace("category.name", "category.parent.parent.parent.name",),)
                .unwrap(),
            &[],
            source,
        )
        .is_err()
    );
    // The former `fields` shorthand is no longer part of the table view.
    assert!(
        parse(&source.replace("    columns:\n", "    fields: [title]\n    columns:\n")).is_err()
    );
    assert!(parse(&source.replace("cardinality: one", "cardinality: invalid")).is_err());
    // Modern column tables must validate their table-level component too.
    let invalid_table_component = source.replace(
        "    columns:\n",
        "    component: {id: attricat.table_edit, version: 1}\n    columns:\n",
    );
    assert!(
        compile(
            parse(&invalid_table_component).unwrap(),
            &[],
            &invalid_table_component
        )
        .is_err()
    );
    assert!(parse(&source.replace("version: 1", "version: -1")).is_err());
}

#[test]
fn parses_extension_type_reference_and_json_primitive() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [price]
attributes:
  - code: price
    extension_type: 'com.acme.commerce:money@^1'
    extension_configuration: '{"currency":"USD"}'
  - code: metadata
    value_type: json
"#;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(compiled.attributes[0].value_type, ValueType::String);
    assert_eq!(
        compiled.attributes[0].extension_type.as_ref().unwrap()["reference"],
        "com.acme.commerce:money@^1"
    );
    assert_eq!(compiled.attributes[1].value_type, ValueType::Json);
}

#[test]
fn edit_views_are_rejected() {
    // Records are edited in place on the detail view.
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
record_schema: '{"type":"object","required":["title","price"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  edit:
    type: stack
    children:
      - {type: field, field: title}
attributes:
  - code: title
    value_type: string
  - code: price
    value_type: number
"#;
    assert!(matches!(
        compile(parse(source).unwrap(), &[], source),
        Err(BlueprintError::EditViewRemoved)
    ));
}

#[test]
fn table_columns_link_only_through_relationships() {
    let source = r#"
format_version: 1
code: product
name: Product
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
  table:
    type: table
    columns:
      - {field: title}
      - {field: category, link: true}
      - {field: category.name, link: true}
attributes:
  - code: title
    value_type: string
  - code: category
    value_type: relationship
    target_blueprint: category
    cardinality: one
"#;
    compile_source(source).unwrap();
    assert!(matches!(
        compile_source(&source.replace("{field: title}", "{field: title, link: true}")),
        Err(BlueprintError::TableColumnLinkRequiresRelationship { field }) if field == "title"
    ));
    // An unknown field is reported as such, not as a misplaced link.
    assert!(matches!(
        compile_source(&source.replace("{field: title}", "{field: missing, link: true}")),
        Err(BlueprintError::UnknownViewField { field, .. }) if field == "missing"
    ));
    assert!(matches!(
        compile_source(&source.replace(
            "{field: category.name, link: true}",
            "{field: category.name, link: true, renderer: {id: attricat.table_display, version: 1}}",
        )),
        Err(BlueprintError::TableColumnLinkWithRenderer { field }) if field == "category.name"
    ));
}

fn compile_source(source: &str) -> Result<attricat_blueprint::CompiledBlueprint, BlueprintError> {
    compile(parse(source)?, &[], source)
}

const STRUCTURAL_BLUEPRINT: &str = r#"
format_version: 1
code: part
name: Part
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [part_number]
unique_keys:
  - code: manufacturer_part
    attributes: [manufacturer, part_number]
  - code: slug
    attributes: [slug]
    scope: context
    case_sensitive: true
attributes:
  - code: part_number
    value_type: string
  - code: slug
    value_type: string
  - code: manufacturer
    value_type: relationship
    target_blueprint: manufacturer
    cardinality: one
  - code: subject
    value_type: relationship
    target_blueprints: [product, material, part]
  - code: parent
    value_type: relationship
    target_blueprint: part
    tree: true
    context_editable: default
  - code: predecessors
    value_type: relationship
    target_blueprints: [part]
    acyclic: true
    context_editable: default
"#;

#[test]
fn compiles_unique_keys_target_sets_and_hierarchies() {
    let compiled = compile_source(STRUCTURAL_BLUEPRINT).unwrap();
    assert_eq!(compiled.unique_keys.len(), 2);
    assert_eq!(compiled.unique_keys[0].scope, "workspace");
    assert!(!compiled.unique_keys[0].case_sensitive);
    assert_eq!(compiled.unique_keys[1].scope, "context");
    assert!(compiled.unique_keys[1].case_sensitive);
    let attribute = |code: &str| {
        compiled
            .attributes
            .iter()
            .find(|attribute| attribute.code == code)
            .unwrap()
            .clone()
    };
    let subject = attribute("subject");
    assert_eq!(subject.target_blueprint, None);
    assert_eq!(subject.target_blueprints, ["product", "material", "part"]);
    let manufacturer = attribute("manufacturer");
    assert_eq!(
        manufacturer.target_blueprint.as_deref(),
        Some("manufacturer")
    );
    assert_eq!(manufacturer.target_blueprints, ["manufacturer"]);
    let parent = attribute("parent");
    assert_eq!(parent.hierarchy.as_deref(), Some("tree"));
    assert_eq!(parent.cardinality, Some(Cardinality::One));
    let predecessors = attribute("predecessors");
    assert_eq!(predecessors.hierarchy.as_deref(), Some("acyclic"));
    assert_eq!(predecessors.cardinality, Some(Cardinality::Many));
    // A one-element list is the single-target form.
    assert_eq!(predecessors.target_blueprint.as_deref(), Some("part"));
}

#[test]
fn rejects_invalid_structural_constraints() {
    let cases = [
        (
            STRUCTURAL_BLUEPRINT.replace(r#"attributes: [slug]"#, r#"attributes: [missing]"#),
            "unknown attribute 'missing'",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(r#"attributes: [slug]"#, r#"attributes: [slug, slug]"#),
            "listed twice",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(r#"attributes: [slug]"#, r#"attributes: [subject]"#),
            "cardinality: one",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(r#"scope: context"#, r#"scope: channel"#),
            "unsupported scope",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(
                "  - code: slug\n    attributes: [slug]",
                "  - code: manufacturer_part\n    attributes: [slug]",
            ),
            "duplicated",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(
                r#"target_blueprints: [product, material, part]"#,
                r#"target_blueprints: [product, product]"#,
            ),
            "listed more than once",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(
                r#"target_blueprints: [product, material, part]"#,
                "target_blueprints: [product]\n    target_blueprint: part",
            ),
            "not both",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(
                "tree: true\n    context_editable: default",
                "tree: true\n    cardinality: many\n    context_editable: default",
            ),
            "at most one target",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(
                "acyclic: true\n    context_editable: default",
                "acyclic: true",
            ),
            "context_editable",
        ),
        (
            STRUCTURAL_BLUEPRINT.replace(
                "target_blueprints: [part]\n    acyclic: true",
                "target_blueprints: [product]\n    acyclic: true",
            ),
            "own blueprint 'part'",
        ),
    ];
    for (source, expected) in cases {
        let error = compile_source(&source).unwrap_err().to_string();
        assert!(error.contains(expected), "{expected}: {error}");
    }

    let scalar_hierarchy = r#"
format_version: 1
code: note
name: Note
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]
attributes:
  - code: title
    value_type: string
    acyclic: true
"#;
    assert!(matches!(
        compile_source(scalar_hierarchy),
        Err(BlueprintError::InvalidAttributeDeclaration(_))
    ));

    let mixin_key = r#"
format_version: 1
code: identity
name: Identity
kind: mixin
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: sku
    value_type: string
"#;
    assert!(
        compile_source(mixin_key)
            .unwrap_err()
            .to_string()
            .contains("only record blueprints")
    );
}

const SUFFIX_SOURCE: &str = r#"
format_version: 1
code: stock_line
name: Stock line
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [note]
  detail:
    type: stack
    children:
      - {type: field, field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {type: field, field: count, suffix: [unit_code]}
      - {type: field, field: note}
  table:
    type: table
    columns:
      - {field: quantity, suffix: [conversion.unit.code, item.base_unit.code]}
      - {field: item.weight, suffix: [item.weight_unit]}
attributes:
  - code: note
    value_type: string
  - code: quantity
    value_type: number
  - code: count
    value_type: integer
  - code: unit_code
    value_type: string
  - code: item
    value_type: relationship
    target_blueprint: item
    cardinality: one
  - code: conversion
    value_type: relationship
    target_blueprint: conversion
    cardinality: one
  - code: lots
    value_type: relationship
    target_blueprint: lot
    cardinality: many
"#;

#[test]
fn suffixes_name_single_valued_paths_on_number_fields() {
    compile_source(SUFFIX_SOURCE).unwrap();
    let replaced = |from: &str, to: &str| {
        assert!(SUFFIX_SOURCE.contains(from), "{from}");
        compile_source(&SUFFIX_SOURCE.replace(from, to))
    };
    assert!(matches!(
        replaced("{type: field, field: note}", "{type: field, field: note, suffix: [unit_code]}"),
        Err(BlueprintError::SuffixRequiresNumber { view, field }) if view == "detail" && field == "note"
    ));
    assert!(matches!(
        replaced("{field: quantity, suffix:", "{field: item, suffix:"),
        Err(BlueprintError::SuffixRequiresNumber { field, .. }) if field == "item"
    ));
    assert!(matches!(
        replaced("suffix: [unit_code]", "suffix: []"),
        Err(BlueprintError::InvalidSuffixList { field, .. }) if field == "count"
    ));
    assert!(matches!(
        replaced("suffix: [unit_code]", "suffix: [unit_code, unit_code]"),
        Err(BlueprintError::InvalidSuffixList { .. })
    ));
    assert!(matches!(
        replaced(
            "suffix: [unit_code]",
            "suffix: [unit_code, item.a, item.b, item.c, item.d]"
        ),
        Err(BlueprintError::InvalidSuffixList { .. })
    ));
    // A many-valued relationship could name several units.
    assert!(matches!(
        replaced("suffix: [unit_code]", "suffix: [lots.unit.code]"),
        Err(BlueprintError::InvalidSuffixPath { path, .. }) if path == "lots.unit.code"
    ));
    // A relationship is not a scalar to show.
    assert!(matches!(
        replaced("suffix: [unit_code]", "suffix: [item]"),
        Err(BlueprintError::InvalidSuffixPath { path, .. }) if path == "item"
    ));
    assert!(matches!(
        replaced("suffix: [unit_code]", "suffix: [item.a.b.c.d]"),
        Err(BlueprintError::InvalidSuffixPath { .. })
    ));
    assert!(matches!(
        replaced("suffix: [unit_code]", "suffix: [missing.code]"),
        Err(BlueprintError::UnknownViewField { field, .. }) if field == "missing"
    ));
}

#[test]
fn grid_columns_range_from_one_to_the_maximum() {
    let grid = |columns: &str| {
        SUFFIX_SOURCE.replace(
            "      - {type: field, field: note}\n",
            &format!("      - {{type: grid, {columns}children: [{{type: field, field: note}}]}}\n"),
        )
    };
    for columns in [
        String::new(),
        "columns: 1, ".to_owned(),
        format!("columns: {MAX_GRID_COLUMNS}, "),
    ] {
        let source = grid(&columns);
        assert!(source.contains("type: grid"));
        compile_source(&source).unwrap();
    }
    for columns in [0, MAX_GRID_COLUMNS + 1] {
        assert!(matches!(
            compile_source(&grid(&format!("columns: {columns}, "))),
            Err(BlueprintError::InvalidGridColumns { view }) if view == "detail"
        ));
    }
    // A detail view that is itself a grid is checked the same way.
    let root = SUFFIX_SOURCE.replace(
        "  detail:\n    type: stack\n",
        "  detail:\n    type: grid\n    columns: 9\n",
    );
    assert!(matches!(
        compile_source(&root),
        Err(BlueprintError::InvalidGridColumns { .. })
    ));
}

const QUICK_CREATE_SOURCE: &str = r#"
format_version: 1
code: contact
name: Contact
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  quick_create:
    type: quick_create
    fields: [name, company]
attributes:
  - code: name
    value_type: string
  - code: company
    value_type: relationship
    target_blueprint: company
    cardinality: one
  - code: tags
    value_type: relationship
    target_blueprint: tag
    cardinality: many
  - code: note
    value_type: string
    readonly: true
  - code: number
    value_type: string
    generated:
      format: 'C-{n}'
  - code: level
    value_type: integer
    balance: {}
"#;

#[test]
fn quick_create_view_lists_settable_attributes_including_relationships() {
    let source = QUICK_CREATE_SOURCE;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.views.get("quick_create"),
        Some(&ViewDefinition::QuickCreate {
            fields: vec!["name".to_owned(), "company".to_owned()],
        })
    );
    let many = source.replace("fields: [name, company]", "fields: [tags]");
    assert!(compile(parse(&many).unwrap(), &[], &many).is_ok());
}

#[test]
fn quick_create_view_rejects_invalid_fields_and_placement() {
    let source = QUICK_CREATE_SOURCE;
    let with = |fields: &str| source.replace("fields: [name, company]", fields);
    let empty = with("fields: []");
    assert!(matches!(
        compile(parse(&empty).unwrap(), &[], &empty),
        Err(BlueprintError::EmptyQuickCreateFields)
    ));
    let duplicate = with("fields: [name, name]");
    assert!(matches!(
        compile(parse(&duplicate).unwrap(), &[], &duplicate),
        Err(BlueprintError::DuplicateQuickCreateField(field)) if field == "name"
    ));
    for unknown in ["missing", "company.name"] {
        let invalid = with(&format!("fields: [{unknown}]"));
        assert!(matches!(
            compile(parse(&invalid).unwrap(), &[], &invalid),
            Err(BlueprintError::UnknownViewField { field, .. }) if field == unknown
        ));
    }
    for unsettable in ["note", "number", "level"] {
        let invalid = with(&format!("fields: [{unsettable}]"));
        assert!(matches!(
            compile(parse(&invalid).unwrap(), &[], &invalid),
            Err(BlueprintError::NonWritableQuickCreateField(field)) if field == unsettable
        ));
    }
    let owned = source.replace(
        "attributes:\n",
        "attributes:\n  - code: lines\n    value_type: owned_records\n    blueprint: contact_line\n    back_link: contact\n",
    );
    let owned = owned.replace("fields: [name, company]", "fields: [lines]");
    assert!(matches!(
        compile(parse(&owned).unwrap(), &[], &owned),
        Err(BlueprintError::NonWritableQuickCreateField(field)) if field == "lines"
    ));
    let renamed = source.replace("  quick_create:\n", "  form:\n");
    assert!(matches!(
        compile(parse(&renamed).unwrap(), &[], &renamed),
        Err(BlueprintError::InvalidQuickCreateView)
    ));
    let mixin = "format_version: 1\ncode: contact_fields\nname: Contact fields\nkind: mixin\nviews:\n  quick_create:\n    type: quick_create\n    fields: [name]\nattributes:\n  - code: name\n    value_type: string\n";
    assert!(matches!(
        compile(parse(mixin).unwrap(), &[], mixin),
        Err(BlueprintError::InvalidQuickCreateView)
    ));
}

const LINKED_CREATE_SOURCE: &str = r#"
format_version: 1
code: company
name: Company
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  linked_create:
    type: linked_create
    actions:
      - {source_blueprint: contact, field: company}
      - {source_blueprint: deal, field: company}
attributes:
  - code: name
    value_type: string
"#;

#[test]
fn linked_create_view_declares_distinct_actions_on_record_blueprints() {
    let source = LINKED_CREATE_SOURCE;
    let compiled = compile(parse(source).unwrap(), &[], source).unwrap();
    assert_eq!(
        compiled.views.get("linked_create"),
        Some(&ViewDefinition::LinkedCreate {
            actions: vec![
                LinkedCreateAction {
                    source_blueprint: "contact".to_owned(),
                    field: "company".to_owned(),
                },
                LinkedCreateAction {
                    source_blueprint: "deal".to_owned(),
                    field: "company".to_owned(),
                },
            ],
        })
    );

    let actions = "      - {source_blueprint: contact, field: company}\n      - {source_blueprint: deal, field: company}\n";
    let empty = source.replace(&format!("    actions:\n{actions}"), "    actions: []\n");
    assert!(matches!(
        compile(parse(&empty).unwrap(), &[], &empty),
        Err(BlueprintError::EmptyLinkedCreateActions)
    ));
    let duplicate = source.replace(
        "{source_blueprint: deal, field: company}",
        "{source_blueprint: contact, field: company}",
    );
    assert!(matches!(
        compile(parse(&duplicate).unwrap(), &[], &duplicate),
        Err(BlueprintError::DuplicateLinkedCreateAction { source_blueprint, field })
            if source_blueprint == "contact" && field == "company"
    ));
    let too_many_actions: String = (0..=MAX_LINKED_CREATE_ACTIONS)
        .map(|index| format!("      - {{source_blueprint: source_{index}, field: company}}\n"))
        .collect();
    let too_many = source.replace(actions, &too_many_actions);
    assert!(matches!(
        compile(parse(&too_many).unwrap(), &[], &too_many),
        Err(BlueprintError::TooManyLinkedCreateActions { max }) if max == MAX_LINKED_CREATE_ACTIONS
    ));
    let bad_code = source.replace("source_blueprint: deal", "source_blueprint: 'a b'");
    assert!(matches!(
        compile(parse(&bad_code).unwrap(), &[], &bad_code),
        Err(BlueprintError::InvalidCode {
            field: "source_blueprint"
        })
    ));
    let renamed = source.replace("  linked_create:\n", "  actions:\n");
    assert!(matches!(
        compile(parse(&renamed).unwrap(), &[], &renamed),
        Err(BlueprintError::InvalidLinkedCreateView)
    ));
    let mixin = source.replace("kind: record", "kind: mixin").replace(
        "  dropdown_option:\n    type: dropdown_option\n    fields: [name]\n",
        "",
    );
    assert!(matches!(
        compile(parse(&mixin).unwrap(), &[], &mixin),
        Err(BlueprintError::InvalidLinkedCreateView)
    ));
}
