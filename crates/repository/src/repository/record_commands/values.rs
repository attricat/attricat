//! Preparing, writing and archiving attribute values.

use super::*;

impl AttricatRepository {
    /// Inserts `values` in order. Each value is resolved and validated as it
    /// is reached, so errors keep their input precedence. Relationship values
    /// are written immediately because their cardinality checks read the
    /// values already written; scalar values are written together at the end
    /// with one archive and one insert.
    pub(in super::super) async fn insert_values_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        values: Vec<NewAttributeValue>,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        self.insert_values_with(transaction, write, record, values, ValueOrigin::Client)
            .await
    }

    /// Writes values the sequence allocator assigned; see
    /// [`Self::generated_values_in`]. Only record creation and migration
    /// call it.
    pub(in super::super) async fn insert_generated_values_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        values: Vec<NewAttributeValue>,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        self.insert_values_with(transaction, write, record, values, ValueOrigin::Generated)
            .await
    }

    pub(in super::super) async fn insert_values_with(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        values: Vec<NewAttributeValue>,
        origin: ValueOrigin,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        let mut inserted: Vec<Option<AttributeValue>> = Vec::with_capacity(values.len());
        let mut scalars: Vec<(usize, PreparedValue)> = Vec::new();
        for value in values {
            let prepared = Self::prepare_value(write, value, origin)?;
            if prepared.relationship.is_some() {
                inserted.push(Some(
                    self.write_prepared_value(transaction, write, record, prepared)
                        .await?,
                ));
            } else {
                scalars.push((inserted.len(), prepared));
                inserted.push(None);
            }
        }
        let distinct_keys = scalars
            .iter()
            .map(|(_, value)| (value.attribute_id, value.context_id))
            .collect::<HashSet<_>>()
            .len();
        if scalars.len() > 1 && distinct_keys == scalars.len() {
            let (positions, prepared): (Vec<_>, Vec<_>) = scalars.into_iter().unzip();
            let written = self
                .write_scalar_values(transaction, write, record, prepared)
                .await?;
            for (position, value) in positions.into_iter().zip(written) {
                inserted[position] = Some(value);
            }
        } else {
            // A repeated attribute and context archives the earlier value of
            // the same write, exactly as one-at-a-time writes do.
            for (position, prepared) in scalars {
                inserted[position] = Some(
                    self.write_prepared_value(transaction, write, record, prepared)
                        .await?,
                );
            }
        }
        Ok(inserted
            .into_iter()
            .map(|value| value.expect("every value was written"))
            .collect())
    }

    /// [`Self::insert_value_in`] for a caller without a write context.
    pub(in super::super) async fn insert_value(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record: &Record,
        value: NewAttributeValue,
    ) -> Result<AttributeValue, RepositoryError> {
        let context = WriteContext::load(transaction, self.workspace_id.0, record).await?;
        self.insert_value_in(transaction, &context, record, value)
            .await
    }

    pub(in super::super) async fn insert_value_in(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        value: NewAttributeValue,
    ) -> Result<AttributeValue, RepositoryError> {
        let prepared = Self::prepare_value(write, value, ValueOrigin::Client)?;
        self.write_prepared_value(transaction, write, record, prepared)
            .await
    }

    /// Resolves a value's context and attribute and validates it without a
    /// database read: selector, editability, kind, native type and schema.
    pub(super) fn prepare_value(
        write: &WriteContext,
        value: NewAttributeValue,
        origin: ValueOrigin,
    ) -> Result<PreparedValue, RepositoryError> {
        let (attribute_id, attribute_code, context_id, payload, target_record_id) = match value {
            NewAttributeValue::Scalar {
                attribute_id,
                attribute_code,
                context_id,
                value,
            } => (attribute_id, attribute_code, context_id, value, None),
            NewAttributeValue::Relationship {
                attribute_id,
                attribute_code,
                context_id,
                target_record_id,
            } => (
                attribute_id,
                attribute_code,
                context_id,
                Value::Null,
                Some(target_record_id),
            ),
        };
        let context_id = write.resolve_context(context_id)?;
        let attribute_label = attribute_code.clone();
        let attribute = write.attribute(attribute_id, attribute_code.as_deref())?;
        if origin == ValueOrigin::Client {
            attribute.ensure_client_writable()?;
        }
        write.ensure_editable(Some(context_id), attribute.context_editable)?;
        if (attribute.value_type == ValueType::Relationship) != target_record_id.is_some() {
            return Err(RepositoryError::AttributeKindMismatch);
        }
        let attribute_id = attribute.id;
        if let Some(target_record_id) = target_record_id {
            let (cardinality, target_cardinality) = attribute.relationship_cardinalities()?;
            return Ok(PreparedValue {
                attribute_id,
                attribute_code: attribute.code.clone(),
                context_id,
                relationship: Some(PreparedRelationship {
                    target_record_id,
                    target_blueprint_codes: attribute.target_blueprint_codes.clone(),
                    cardinality,
                    target_cardinality,
                }),
                native: None,
            });
        }
        let native = NativeValue::parse(attribute.value_type, payload)?;
        if let Some(schema) = &attribute.value_schema
            && let Some(error) = validate_json_schema(schema, &native.json())
                .map_err(|message| RepositoryError::AttributeValueSchemaMismatch {
                    attribute: attribute_label
                        .clone()
                        .unwrap_or_else(|| attribute_id.to_string()),
                    instance_path: String::new(),
                    message,
                })?
                .into_iter()
                .next()
        {
            return Err(RepositoryError::AttributeValueSchemaMismatch {
                attribute: attribute_label.unwrap_or_else(|| attribute_id.to_string()),
                instance_path: error.instance_path,
                message: error.message,
            });
        }
        Ok(PreparedValue {
            attribute_id,
            attribute_code: attribute.code.clone(),
            context_id,
            relationship: None,
            native: Some(native),
        })
    }

    /// Writes one prepared value: relationship target and cardinality checks,
    /// then archive the current value and insert the new one.
    pub(super) async fn write_prepared_value(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        prepared: PreparedValue,
    ) -> Result<AttributeValue, RepositoryError> {
        write.values_changed();
        let PreparedValue {
            attribute_id,
            attribute_code,
            context_id,
            relationship,
            native,
        } = prepared;
        let target_record_id = relationship
            .as_ref()
            .map(|relationship| relationship.target_record_id);
        if let Some(relationship) = &relationship {
            self.validate_relationship_target(
                transaction,
                relationship.target_record_id,
                &relationship.target_blueprint_codes,
            )
            .await?;
            self.validate_relationship_cardinality(
                transaction,
                write,
                CardinalityCheck {
                    record,
                    attribute_id,
                    attribute_code: &attribute_code,
                    cardinality: relationship.cardinality,
                    target_cardinality: relationship.target_cardinality,
                    context_id: Some(context_id),
                    target_record_id: relationship.target_record_id,
                },
            )
            .await?;
        }

        if !write.unwritten_key(record.id, attribute_id, Some(context_id)) {
            self.archive_current_value(
                transaction,
                record.id,
                attribute_id,
                Some(context_id),
                target_record_id,
            )
            .await?;
        }
        write.mark_written(record.id, attribute_id, Some(context_id));

        let query = sqlx::query_as::<_, Db<AttributeValue>>(
            r#"INSERT INTO attribute_values (
                    id, workspace_id, record_id, attribute_id, context_id, relationship_target_record_id, active,
                    value_text, value_number, value_integer, value_boolean, value_date, value_datetime,
                    value_time, value_time_zone, value_json
                ) VALUES ($1, $2, $3, $4, $5, $6, true, $7, $8, $9, $10, $11, $12, $13, $14, $15)
                RETURNING id, record_id, attribute_id,
                    'null'::jsonb AS value,
                    relationship_target_record_id, context_id, active, created_at"#,
        )
        .bind(Uuid::new_v4())
        .bind(self.workspace_id.0)
        .bind(record.id)
        .bind(attribute_id)
        .bind(context_id)
        .bind(target_record_id);
        let query = native
            .map(NativeValue::into_columns)
            .unwrap_or_default()
            .bind(query);
        Ok(query.fetch_one(&mut **transaction).await?.into_domain())
    }

    /// Writes scalar values with distinct `(attribute, context)` keys: one
    /// statement archives every current value, one inserts every new value.
    /// Returns the inserted values in input order.
    pub(super) async fn write_scalar_values(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        prepared: Vec<PreparedValue>,
    ) -> Result<Vec<AttributeValue>, RepositoryError> {
        write.values_changed();
        let attribute_ids: Vec<Uuid> = prepared.iter().map(|value| value.attribute_id).collect();
        let context_ids: Vec<Uuid> = prepared.iter().map(|value| value.context_id).collect();
        // A new record's keys this write has not filled hold nothing yet.
        let (archived_attributes, archived_contexts): (Vec<Uuid>, Vec<Uuid>) = attribute_ids
            .iter()
            .zip(&context_ids)
            .filter(|(attribute_id, context_id)| {
                !write.unwritten_key(record.id, **attribute_id, Some(**context_id))
            })
            .map(|(attribute_id, context_id)| (*attribute_id, *context_id))
            .unzip();
        if !archived_attributes.is_empty() {
            self.archive_current_scalar_values(
                transaction,
                record.id,
                &archived_attributes,
                &archived_contexts,
            )
            .await?;
        }
        for (attribute_id, context_id) in attribute_ids.iter().zip(&context_ids) {
            write.mark_written(record.id, *attribute_id, Some(*context_id));
        }
        let ids: Vec<Uuid> = prepared.iter().map(|_| Uuid::new_v4()).collect();
        let mut text = Vec::with_capacity(prepared.len());
        let mut number = Vec::with_capacity(prepared.len());
        let mut integer = Vec::with_capacity(prepared.len());
        let mut boolean = Vec::with_capacity(prepared.len());
        let mut date = Vec::with_capacity(prepared.len());
        let mut datetime = Vec::with_capacity(prepared.len());
        let mut time = Vec::with_capacity(prepared.len());
        let mut time_zone = Vec::with_capacity(prepared.len());
        let mut json = Vec::with_capacity(prepared.len());
        for value in prepared {
            let columns = value
                .native
                .map(NativeValue::into_columns)
                .unwrap_or_default();
            text.push(columns.text);
            number.push(columns.number);
            integer.push(columns.integer);
            boolean.push(columns.boolean);
            date.push(columns.date);
            datetime.push(columns.datetime);
            time.push(columns.time);
            time_zone.push(columns.time_zone);
            json.push(columns.json);
        }
        let mut rows = sqlx::query_as::<_, Db<AttributeValue>>(
            r#"INSERT INTO attribute_values (
                    id, workspace_id, record_id, attribute_id, context_id, relationship_target_record_id, active,
                    value_text, value_number, value_integer, value_boolean, value_date, value_datetime,
                    value_time, value_time_zone, value_json
                )
                SELECT v.id, $1, $2, v.attribute_id, v.context_id, NULL, true,
                       v.value_text, v.value_number, v.value_integer, v.value_boolean, v.value_date,
                       v.value_datetime, v.value_time, v.value_time_zone, v.value_json
                FROM UNNEST($3::uuid[], $4::uuid[], $5::uuid[], $6::text[], $7::numeric[],
                            $8::int8[], $9::bool[], $10::date[], $11::timestamptz[], $12::time[],
                            $13::text[], $14::jsonb[])
                     AS v(id, attribute_id, context_id, value_text, value_number, value_integer,
                          value_boolean, value_date, value_datetime, value_time, value_time_zone,
                          value_json)
                RETURNING id, record_id, attribute_id,
                    'null'::jsonb AS value,
                    relationship_target_record_id, context_id, active, created_at"#,
        )
        .bind(self.workspace_id.0)
        .bind(record.id)
        .bind(&ids)
        .bind(&attribute_ids)
        .bind(&context_ids)
        .bind(text)
        .bind(number)
        .bind(integer)
        .bind(boolean)
        .bind(date)
        .bind(datetime)
        .bind(time)
        .bind(time_zone)
        .bind(json)
        .fetch_all(&mut **transaction)
        .await?
        .into_iter()
        .map(|row| {
            let value: AttributeValue = row.into_domain();
            (value.id, value)
        })
        .collect::<HashMap<_, _>>();
        Ok(ids
            .iter()
            .map(|id| rows.remove(id).expect("every inserted value is returned"))
            .collect())
    }

    pub(super) async fn remove_scalar_value(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        write: &WriteContext,
        record: &Record,
        selector: AttributeValueSelector,
    ) -> Result<(), RepositoryError> {
        validate_attribute_selector_code(&selector.attribute_code)?;
        let context_id = Some(write.resolve_context(selector.context_id)?);
        let attribute = write
            .by_code(&selector.attribute_code)
            .ok_or(RepositoryError::AttributeNotApplicable)?;
        if attribute.value_type == ValueType::Relationship {
            return Err(RepositoryError::AttributeKindMismatch);
        }
        attribute.ensure_client_writable()?;
        write.ensure_editable(context_id, attribute.context_editable)?;
        write.values_changed();
        self.archive_current_value(transaction, record.id, attribute.id, context_id, None)
            .await?;
        Ok(())
    }

    /// [`Self::archive_current_value`] for many scalar `(attribute, context)`
    /// keys of one record in one statement.
    pub(super) async fn archive_current_scalar_values(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        attribute_ids: &[Uuid],
        context_ids: &[Uuid],
    ) -> Result<(), RepositoryError> {
        sqlx::query(
            r#"WITH keys AS (
                    SELECT * FROM UNNEST($2::uuid[], $3::uuid[]) AS k(attribute_id, context_id)
                ), file_references AS MATERIALIZED (
                    SELECT r.attribute_value_id, r.workspace_id, r.file_id, r.position
                    FROM attribute_file_references r
                    JOIN attribute_values av ON av.id = r.attribute_value_id
                    JOIN keys ON keys.attribute_id = av.attribute_id AND keys.context_id = av.context_id
                    WHERE av.record_id = $1
                      AND av.workspace_id = $4
                      AND av.relationship_target_record_id IS NULL
                ), archived AS (
                    DELETE FROM attribute_values av
                    USING keys
                    WHERE av.record_id = $1
                      AND av.workspace_id = $4
                      AND av.attribute_id = keys.attribute_id
                      AND av.context_id = keys.context_id
                      AND av.relationship_target_record_id IS NULL
                    RETURNING av.*
                ), stored AS (
                    INSERT INTO attribute_value_history (
                        id, workspace_id, record_id, attribute_id, context_id, relationship_target_record_id, active,
                        value_text, value_number, value_integer, value_boolean, value_date, value_datetime,
                        value_time, value_time_zone, value_json, created_at
                    )
                    SELECT id, workspace_id, record_id, attribute_id, context_id, relationship_target_record_id, active,
                           value_text, value_number, value_integer, value_boolean, value_date, value_datetime,
                           value_time, value_time_zone, value_json, created_at
                    FROM archived
                    RETURNING id, workspace_id, archived_at
                )
                INSERT INTO attribute_file_reference_history (
                    attribute_value_history_id, attribute_value_history_archived_at, workspace_id, file_id, position
                )
                SELECT stored.id, stored.archived_at, file_references.workspace_id, file_references.file_id, file_references.position
                FROM file_references JOIN stored
                  ON stored.id = file_references.attribute_value_id
                 AND stored.workspace_id = file_references.workspace_id"#,
        )
        .bind(record_id)
        .bind(attribute_ids)
        .bind(context_ids)
        .bind(self.workspace_id.0)
        .execute(&mut **transaction)
        .await?;
        Ok(())
    }

    pub(in super::super) async fn archive_current_value(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
        attribute_id: Uuid,
        context_id: Option<Uuid>,
        relationship_target_record_id: Option<Uuid>,
    ) -> Result<Option<AttributeValue>, RepositoryError> {
        sqlx::query_as::<_, Db<AttributeValue>>(
            r#"WITH file_references AS MATERIALIZED (
                    SELECT r.attribute_value_id, r.workspace_id, r.file_id, r.position
                    FROM attribute_file_references r
                    JOIN attribute_values av ON av.id = r.attribute_value_id
                    WHERE av.record_id = $1
                      AND av.workspace_id = $5
                      AND av.attribute_id = $2
                      AND av.context_id IS NOT DISTINCT FROM $3
                      AND av.relationship_target_record_id IS NOT DISTINCT FROM $4
                ), archived AS (
                    DELETE FROM attribute_values
                    WHERE record_id = $1
                      AND workspace_id = $5
                      AND attribute_id = $2
                      AND context_id IS NOT DISTINCT FROM $3
                      AND relationship_target_record_id IS NOT DISTINCT FROM $4
                    RETURNING *
                ), stored AS (
                    INSERT INTO attribute_value_history (
                        id, workspace_id, record_id, attribute_id, context_id, relationship_target_record_id, active,
                        value_text, value_number, value_integer, value_boolean, value_date, value_datetime,
                        value_time, value_time_zone, value_json, created_at
                    )
                    SELECT id, workspace_id, record_id, attribute_id, context_id, relationship_target_record_id, active,
                           value_text, value_number, value_integer, value_boolean, value_date, value_datetime,
                           value_time, value_time_zone, value_json, created_at
                    FROM archived
                    RETURNING id, workspace_id, archived_at
                ), copied_references AS (
                    INSERT INTO attribute_file_reference_history (
                        attribute_value_history_id, attribute_value_history_archived_at, workspace_id, file_id, position
                    )
                    SELECT stored.id, stored.archived_at, file_references.workspace_id, file_references.file_id, file_references.position
                    FROM file_references JOIN stored
                      ON stored.id = file_references.attribute_value_id
                     AND stored.workspace_id = file_references.workspace_id
                )
                SELECT id, record_id, attribute_id, 'null'::jsonb AS value,
                       relationship_target_record_id, context_id, active, created_at
                FROM archived"#,
        )
        .bind(record_id)
        .bind(attribute_id)
        .bind(context_id)
        .bind(relationship_target_record_id)
        .bind(self.workspace_id.0)
        .fetch_optional(&mut **transaction)
        .await
        .map(IntoDomain::into_domain)
        .map_err(Into::into)
    }

    pub(super) async fn touch_record(
        &self,
        transaction: &mut Transaction<'_, Postgres>,
        record_id: Uuid,
    ) -> Result<(), RepositoryError> {
        sqlx::query("UPDATE records SET updated_at = now() WHERE id = $1 AND workspace_id = $2")
            .bind(record_id)
            .bind(self.workspace_id.0)
            .execute(&mut **transaction)
            .await?;
        Ok(())
    }
}
