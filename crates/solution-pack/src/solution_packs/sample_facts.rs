//! Checking sample data against the pack's effective blueprints.

use super::*;

pub(super) fn validate_sample_resource(
    manifest: &SolutionPackManifest,
    files: &BTreeMap<String, Vec<u8>>,
    blueprints: &BTreeMap<String, SolutionPackBlueprint>,
    seeds: &ValidatedSeeds,
) -> Result<Option<ValidatedSampleData>, SolutionPackError> {
    let Some(resource) = &manifest.resources.sample_data else {
        return Ok(None);
    };
    let declared_blueprints = manifest
        .resources
        .blueprints
        .iter()
        .map(|blueprint| blueprint.key.as_str())
        .collect::<BTreeSet<_>>();
    let declared_contexts = seeds
        .contexts
        .keys()
        .map(String::as_str)
        .collect::<BTreeSet<_>>();
    let declared_files = resource
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect::<BTreeSet<_>>();
    let sample = validate_sample_data(
        &files[&resource.path],
        &declared_blueprints,
        &declared_contexts,
        &declared_files,
    )
    .map_err(SolutionPackError::Invalid)?;
    for (path, file) in &sample.files {
        crate::solution_pack_sample_data::validate_sample_file_bytes(
            &file.media_type,
            &files[path],
        )
        .map_err(|error| SolutionPackError::Invalid(format!("'{path}': {error}")))?;
    }
    validate_effective_sample_facts(&sample, blueprints, files)?;
    crate::solution_pack_sample_data::validate_sample_unique_keys(
        &sample,
        blueprints,
        &seeds.contexts,
    )
    .map_err(SolutionPackError::Invalid)?;
    Ok(Some(sample))
}

fn validate_effective_sample_facts(
    sample: &ValidatedSampleData,
    blueprints: &BTreeMap<String, SolutionPackBlueprint>,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<(), SolutionPackError> {
    for record in &sample.declaration.records {
        let blueprint = &blueprints[&record.blueprint];
        if blueprint.kind() != BlueprintKind::Record {
            return invalid(format!(
                "sample record '{}' must reference a record blueprint",
                record.key
            ));
        }
        let attributes = blueprint
            .effective_attributes()
            .iter()
            .map(|attribute| (attribute.code.as_str(), attribute))
            .collect::<HashMap<_, _>>();
        let explicit_attributes = explicit_fact_attribute_codes(record);
        for attribute in blueprint.effective_attributes() {
            prohibited_attribute_code(&attribute.code).map_err(SolutionPackError::Invalid)?;
            if let Some(default) = attribute
                .default_value
                .as_ref()
                .filter(|_| !explicit_attributes.contains(attribute.code.as_str()))
            {
                validate_sample_value_for_attribute(default, attribute, true)?;
            }
        }
        for fact in &record.facts {
            let code = fact
                .attribute
                .rsplit('/')
                .next()
                .expect("validated attribute reference");
            let attribute = attributes.get(code).ok_or_else(|| {
                SolutionPackError::Invalid(format!(
                    "sample record '{}' references unknown attribute '{}'",
                    record.key, fact.attribute
                ))
            })?;
            if attribute.readonly
                || matches!(
                    attribute.value_type,
                    ValueType::Relationship | ValueType::File
                )
            {
                return invalid(format!(
                    "sample record '{}' fact '{}' is read-only or non-scalar",
                    record.key, fact.attribute
                ));
            }
            // Status values follow workspace transitions and principals name
            // workspace users or teams, so samples leave them to defaults.
            if attribute.value_schema.as_ref().is_some_and(|schema| {
                schema
                    .get(attricat_validation::status::STATUS_KEY)
                    .is_some()
                    || schema
                        .get(attricat_validation::principal::PRINCIPAL_KEY)
                        .is_some()
            }) {
                return invalid(format!(
                    "sample record '{}' cannot set status or principal attribute '{}'",
                    record.key, fact.attribute
                ));
            }
            validate_sample_context_editable(&record.key, fact.context.as_ref(), attribute)?;
            validate_sample_value_for_attribute(&fact.value, attribute, false)?;
        }
        for relationship in &record.relationships {
            let code = relationship
                .attribute
                .rsplit('/')
                .next()
                .expect("validated attribute reference");
            let attribute = attributes.get(code).ok_or_else(|| {
                SolutionPackError::Invalid(format!(
                    "sample record '{}' references unknown relationship '{}'",
                    record.key, relationship.attribute
                ))
            })?;
            if attribute.readonly || attribute.value_type != ValueType::Relationship {
                return invalid(format!(
                    "sample record '{}' relationship '{}' is not writable relationship data",
                    record.key, relationship.attribute
                ));
            }
            if attribute.cardinality == Some(Cardinality::One) && relationship.targets.len() != 1 {
                return invalid(format!(
                    "sample record '{}' relationship '{}' exceeds cardinality one",
                    record.key, relationship.attribute
                ));
            }
            validate_sample_context_editable(
                &record.key,
                relationship.context.as_ref(),
                attribute,
            )?;
        }
        for value in &record.files {
            let code = value
                .attribute
                .rsplit('/')
                .next()
                .expect("validated attribute reference");
            let attribute = attributes.get(code).ok_or_else(|| {
                SolutionPackError::Invalid(format!(
                    "sample record '{}' references unknown file attribute '{}'",
                    record.key, value.attribute
                ))
            })?;
            let policy = attribute
                .file_policy
                .as_ref()
                .filter(|_| attribute.value_type == ValueType::File && !attribute.readonly)
                .ok_or_else(|| {
                    SolutionPackError::Invalid(format!(
                        "sample record '{}' attribute '{}' is not a writable file attribute",
                        record.key, value.attribute
                    ))
                })?;
            if policy.cardinality == Cardinality::One && value.files.len() != 1 {
                return invalid(format!(
                    "sample record '{}' file attribute '{}' accepts one file",
                    record.key, value.attribute
                ));
            }
            validate_sample_context_editable(&record.key, value.context.as_ref(), attribute)?;
            for file in &value.files {
                if !policy.allows(
                    &file.media_type,
                    &file.filename,
                    files[&file.path].len() as u64,
                ) {
                    return invalid(format!(
                        "sample file '{}' is not allowed by the file policy of '{}'",
                        file.path, value.attribute
                    ));
                }
            }
        }
    }
    Ok(())
}

fn validate_sample_context_editable(
    record: &str,
    context: Option<&String>,
    attribute: &attricat_blueprint::EffectiveAttribute,
) -> Result<(), SolutionPackError> {
    if context.is_some() && attribute.context_editable == ContextEditable::Default {
        return invalid(format!(
            "sample record '{record}' sets attribute '{}' outside the default context",
            attribute.code
        ));
    }
    Ok(())
}

fn validate_sample_value_for_attribute(
    value: &Value,
    attribute: &attricat_blueprint::EffectiveAttribute,
    defaulted: bool,
) -> Result<(), SolutionPackError> {
    let exact_time = value.as_object().and_then(|object| {
        (object.len() == 2).then(|| {
            (
                object.get("time").and_then(Value::as_str),
                object.get("time_zone").and_then(Value::as_str),
            )
        })
    });
    let valid_type = validates_native_value(attribute.value_type, value)
        && (value.is_object()
            == (attribute.value_type == ValueType::Time
                && exact_time
                    .is_some_and(|(time, time_zone)| time.is_some() && time_zone.is_some())));
    if !valid_type {
        return invalid(format!(
            "sample {} for attribute '{}' has the wrong native scalar type",
            if defaulted { "default" } else { "fact" },
            attribute.code
        ));
    }
    prohibited_attribute_code(&attribute.code).map_err(SolutionPackError::Invalid)?;
    match value {
        Value::String(value)
            if matches!(attribute.value_type, ValueType::Date | ValueType::Datetime) =>
        {
            crate::solution_pack_sample_data::prohibited_temporal_scalar(&attribute.code, value)
                .map_err(SolutionPackError::Invalid)
        }
        Value::Object(object) => {
            let time = object["time"].as_str().expect("validated time string");
            let time_zone = object["time_zone"]
                .as_str()
                .expect("validated time-zone string");
            crate::solution_pack_sample_data::prohibited_temporal_scalar(&attribute.code, time)
                .map_err(SolutionPackError::Invalid)?;
            prohibited_scalar(&attribute.code, time_zone).map_err(SolutionPackError::Invalid)
        }
        Value::String(value) => {
            prohibited_scalar(&attribute.code, value).map_err(SolutionPackError::Invalid)
        }
        Value::Number(value) => prohibited_numeric(&attribute.code, &value.to_string())
            .map_err(SolutionPackError::Invalid),
        Value::Bool(_) => Ok(()),
        _ => unreachable!("type checked above"),
    }
}

fn validates_native_value(value_type: ValueType, value: &Value) -> bool {
    match value_type {
        ValueType::String => value.is_string(),
        ValueType::Number => value
            .as_number()
            .is_some_and(|value| value.to_string().parse::<rust_decimal::Decimal>().is_ok()),
        ValueType::Integer => value.as_i64().is_some(),
        ValueType::Boolean => value.is_boolean(),
        ValueType::Date => value
            .as_str()
            .is_some_and(|value| value.parse::<chrono::NaiveDate>().is_ok()),
        ValueType::Datetime => value
            .as_str()
            .is_some_and(|value| value.parse::<chrono::DateTime<chrono::Utc>>().is_ok()),
        ValueType::Time => value.as_object().is_some_and(|value| {
            value
                .get("time")
                .and_then(Value::as_str)
                .is_some_and(|value| value.parse::<chrono::NaiveTime>().is_ok())
                && value
                    .get("time_zone")
                    .and_then(Value::as_str)
                    .is_some_and(|value| value.parse::<chrono_tz::Tz>().is_ok())
        }),
        ValueType::Json => true,
        ValueType::File | ValueType::Relationship | ValueType::OwnedRecords => false,
    }
}
