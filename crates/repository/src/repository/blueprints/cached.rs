//! Cached revisions and the details decorated onto them.

use super::*;

impl AttricatRepository {
    /// Table paths of a revision. A published revision's paths only follow
    /// other published revisions, so they are cached for the request's
    /// catalog generation, which publication advances. Drafts and reads
    /// without generations resolve them every time.
    async fn table_path_attributes(
        &self,
        blueprint: &Blueprint,
        attributes: &[Attribute],
    ) -> Result<Vec<TablePathAttribute>, RepositoryError> {
        let generations = self
            .generations()
            .filter(|_| blueprint.status == RevisionStatus::Published);
        let Some(generations) = generations else {
            return self
                .resolve_table_path_attributes(blueprint, attributes)
                .await;
        };
        let key = CacheKey::new(
            "blueprint_table_paths",
            &[
                &self.workspace_id.0,
                &blueprint.id,
                &blueprint.version,
                &generations.attricat_generation,
            ],
        );
        let paths = self
            .cache
            .fetch(key, &[], Policy::Generation, || {
                self.resolve_table_path_attributes(blueprint, attributes)
            })
            .await?;
        Ok((*paths).clone())
    }

    /// The published blueprint whose `owned_records` attribute owns the
    /// records of `blueprint`. It follows other blueprints' publications,
    /// so a published revision's owner is cached for the request's catalog
    /// generation.
    async fn blueprint_owner(
        &self,
        blueprint: &Blueprint,
    ) -> Result<Option<BlueprintOwner>, RepositoryError> {
        if blueprint.kind != attricat_blueprint::BlueprintKind::Record.as_str() {
            return Ok(None);
        }
        let Some(generations) = self.generations() else {
            return self.resolve_blueprint_owner(&blueprint.code).await;
        };
        let key = CacheKey::new(
            "blueprint_owner",
            &[
                &self.workspace_id.0,
                &blueprint.code,
                &generations.attricat_generation,
            ],
        );
        let owner = self
            .cache
            .fetch(key, &[], Policy::Generation, || {
                self.resolve_blueprint_owner(&blueprint.code)
            })
            .await?;
        Ok((*owner).clone())
    }

    async fn resolve_blueprint_owner(
        &self,
        code: &str,
    ) -> Result<Option<BlueprintOwner>, RepositoryError> {
        // Publication lets one blueprint own another's records at most; the
        // first by code keeps the answer stable should that ever not hold.
        let owner: Option<(String, String, String)> = sqlx::query_as(
            r#"SELECT latest.code, a.code, a.back_link FROM (
                   SELECT DISTINCT ON (id) id, version, code FROM blueprints
                   WHERE workspace_id = $1 AND kind = $3 AND status = $4 AND deleted_at IS NULL
                   ORDER BY id, version DESC) latest
               JOIN attributes a ON a.workspace_id = $1 AND a.blueprint_id = latest.id
                AND a.blueprint_version = latest.version AND a.deleted_at IS NULL
               WHERE a.owned_blueprint_code = $2 AND a.back_link IS NOT NULL
                 AND latest.code <> $2
               ORDER BY latest.code, a.code
               LIMIT 1"#,
        )
        .bind(self.workspace_id.0)
        .bind(code)
        .bind(attricat_blueprint::BlueprintKind::Record.as_str())
        .bind(RevisionStatus::Published.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(
            owner.map(|(blueprint, attribute, back_link)| BlueprintOwner {
                blueprint,
                attribute,
                back_link,
            }),
        )
    }

    async fn resolve_table_path_attributes(
        &self,
        blueprint: &Blueprint,
        attributes: &[Attribute],
    ) -> Result<Vec<TablePathAttribute>, RepositoryError> {
        let Some(columns) = blueprint
            .views
            .get("table")
            .and_then(|table| table.get("columns"))
            .and_then(Value::as_array)
        else {
            return Ok(Vec::new());
        };
        let mut resolved = Vec::new();
        // Columns through the same relationships share their targets' loads.
        let mut loaded = LoadedBlueprints::new();
        for path in columns
            .iter()
            .filter_map(|column| column.get("field").and_then(Value::as_str))
        {
            let parts: Vec<_> = path.split('.').collect();
            let Some(first) = attributes
                .iter()
                .find(|attribute| attribute.code == parts[0])
            else {
                continue;
            };
            if parts.len() == 1 {
                // A relationship column shows its linked records' labels and
                // does not sort.
                resolved.push(TablePathAttribute {
                    code: path.to_owned(),
                    value_type: first.value_type,
                    sortable: !matches!(
                        first.value_type,
                        ValueType::File | ValueType::Json | ValueType::Relationship
                    ),
                    declared_on: None,
                    name: None,
                    blueprint_name: None,
                });
                continue;
            }
            // A path that no longer resolves, such as one whose targets now
            // disagree on a segment, is left out rather than failing reads.
            let path_attribute = match walk_relationship_path(
                path,
                &parts,
                (&blueprint.code, attributes),
                OnceLoader {
                    inner: self,
                    loaded: &mut loaded,
                },
            )
            .await
            {
                Ok(path_attribute) => path_attribute,
                Err(PathWalkError::Path { .. }) => continue,
                Err(PathWalkError::Repository(error)) => return Err(error),
            };
            let value_type = path_attribute.leaf.value_type;
            if !matches!(value_type, ValueType::Relationship | ValueType::File) {
                // The blueprint that declares the leaf, when only one does;
                // a path into several would be misnamed by any one of them.
                let targets = path_attribute.hops.targets();
                let declaring = path_attribute
                    .partially_declared_on
                    .as_ref()
                    .map_or(targets.len(), Vec::len);
                let blueprint_name = (declaring == 1)
                    .then(|| {
                        targets
                            .iter()
                            .find(|target| target.id == path_attribute.leaf.blueprint_id)
                            .and_then(|target| target.name.clone())
                    })
                    .flatten();
                resolved.push(TablePathAttribute {
                    code: path.to_owned(),
                    value_type,
                    sortable: path_attribute.hops.single_valued && value_type != ValueType::Json,
                    declared_on: path_attribute.partially_declared_on,
                    name: path_attribute.leaf.name.clone(),
                    blueprint_name,
                });
            }
        }
        Ok(resolved)
    }

    /// The cache key of a published revision's row and attributes, by ID.
    pub(super) fn revision_key(&self, blueprint_id: Uuid, version: i64) -> CacheKey {
        CacheKey::new(
            "blueprint_revision",
            &[&self.workspace_id.0, &blueprint_id, &version],
        )
    }

    /// The family of revision `version` of blueprint `code`, to find its
    /// cached revision by ID. A code names one family until a catalog reset
    /// deletes it and a new family takes the code; the reset advances the
    /// catalog generation, so the lookup is cached at this request's
    /// generation, and read from the table without one.
    pub(super) async fn revision_family(
        &self,
        code: &str,
        version: i64,
    ) -> Result<Option<Uuid>, RepositoryError> {
        let query = || async {
            Ok::<_, RepositoryError>(
                sqlx::query_scalar(
                    "SELECT id FROM blueprints WHERE workspace_id = $1 AND code = $2 AND version = $3 AND deleted_at IS NULL",
                )
                .bind(self.workspace_id.0)
                .bind(code)
                .bind(version)
                .fetch_optional(&self.pool)
                .await?,
            )
        };
        let Some(generations) = self.generations() else {
            return query().await;
        };
        let key = CacheKey::new(
            "blueprint_revision_family",
            &[
                &self.workspace_id.0,
                &code,
                &version,
                &generations.attricat_generation,
            ],
        );
        Ok(*self
            .cache
            .fetch(key, &[], Policy::Generation, query)
            .await?)
    }

    /// A published revision previously cached by a committed read. A
    /// transaction may consult this, but never fills it: it could see a
    /// publication of its own that is later rolled back.
    pub(in super::super) async fn cached_published_revision(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Option<Arc<CachedRevision>> {
        self.cached_revision(&self.revision_key(blueprint_id, version))
            .await
    }

    /// The latest published revision of a family at this request's catalog
    /// generation (publication advances it), or `None` without generations.
    pub(super) async fn latest_published_revision(
        &self,
        by: LatestBy<'_>,
    ) -> Result<Option<Option<(Uuid, i64)>>, RepositoryError> {
        let Some(generations) = self.generations() else {
            return Ok(None);
        };
        let workspace_id = self.workspace_id.0;
        let key = match by {
            LatestBy::Id(id) => CacheKey::new(
                "blueprint_latest_id",
                &[&workspace_id, &id, &generations.attricat_generation],
            ),
            LatestBy::Code(code) => CacheKey::new(
                "blueprint_latest_code",
                &[&workspace_id, &code, &generations.attricat_generation],
            ),
        };
        let latest = self
            .cache
            .fetch(key, &[], Policy::Generation, || async {
                self.query_latest_published(by).await
            })
            .await?;
        Ok(Some(*latest))
    }

    /// The latest published revision of a family, read from the database.
    pub(super) async fn query_latest_published(
        &self,
        by: LatestBy<'_>,
    ) -> Result<Option<(Uuid, i64)>, RepositoryError> {
        Ok(match by {
            LatestBy::Id(id) => sqlx::query_as(LATEST_PUBLISHED_BY_ID).bind(id),
            LatestBy::Code(code) => sqlx::query_as(LATEST_PUBLISHED_BY_CODE).bind(code),
        }
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?)
    }

    /// A revision's `blueprints` row, without its attributes.
    pub(super) async fn blueprint_revision_row(
        &self,
        blueprint_id: Uuid,
        version: i64,
    ) -> Result<Option<Blueprint>, RepositoryError> {
        Ok(sqlx::query_as::<_, Db<Blueprint>>(AssertSqlSafe(format!(
            r#"SELECT {BLUEPRINT_COLUMNS}
               FROM blueprints
               WHERE id = $1 AND version = $2 AND workspace_id = $3 AND deleted_at IS NULL"#
        )))
        .bind(blueprint_id)
        .bind(version)
        .bind(self.workspace_id.0)
        .fetch_optional(&self.pool)
        .await?
        .into_domain())
    }

    /// A cached published revision, by ID or by code.
    pub(super) async fn cached_revision(&self, key: &CacheKey) -> Option<Arc<CachedRevision>> {
        self.cache.get::<CachedRevision>(key).await
    }

    /// A cached published revision, decorated for the reader; `None` on a
    /// cache miss.
    pub(super) async fn cached_decorated_revision(
        &self,
        key: &CacheKey,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        let Some(revision) = self.cached_revision(key).await else {
            return Ok(None);
        };
        let (blueprint, attributes) = revision.as_ref().clone();
        self.decorate_revision(blueprint, attributes)
            .await
            .map(Some)
    }

    /// The revision's attributes with their descriptions. Published revisions
    /// and the mixin revisions they pin never change, so their row and
    /// described attributes are cached; drafts are always read from the table.
    pub(super) async fn revision_attributes(
        &self,
        blueprint: &Blueprint,
    ) -> Result<Vec<Attribute>, RepositoryError> {
        if blueprint.status != RevisionStatus::Published {
            let attributes = self
                .list_attributes(blueprint.id, blueprint.version)
                .await?;
            return self.describe(&blueprint.definition, attributes).await;
        }
        let key = self.revision_key(blueprint.id, blueprint.version);
        if let Some(revision) = self.cached_revision(&key).await {
            return Ok(revision.1.clone());
        }
        let attributes = self
            .describe(
                &blueprint.definition,
                self.list_attributes(blueprint.id, blueprint.version)
                    .await?,
            )
            .await?;
        let revision = Arc::new((blueprint.clone(), attributes.clone()));
        self.cache
            .insert(key, revision, &[], Policy::Immutable)
            .await;

        Ok(attributes)
    }

    pub(super) async fn with_attributes(
        &self,
        blueprint: Option<Blueprint>,
    ) -> Result<Option<BlueprintWithAttributes>, RepositoryError> {
        match blueprint {
            Some(blueprint) => {
                let attributes = self.revision_attributes(&blueprint).await?;
                self.decorate_revision(blueprint, attributes)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    }

    /// Fills attribute descriptions from the definition, including those an
    /// attribute selected from a mixin takes from the mixin.
    async fn describe(
        &self,
        definition: &str,
        mut attributes: Vec<Attribute>,
    ) -> Result<Vec<Attribute>, RepositoryError> {
        let selected = selected_descriptions(&self.pool, self.workspace_id.0, definition).await?;
        describe_attributes(definition, &mut attributes, &selected);
        Ok(attributes)
    }

    /// Adds read-time state to a revision of described attributes: extension
    /// type availability and table paths, which follow other blueprints and
    /// enabled extensions.
    async fn decorate_revision(
        &self,
        blueprint: Blueprint,
        mut attributes: Vec<Attribute>,
    ) -> Result<BlueprintWithAttributes, RepositoryError> {
        // Availability is presentation-only metadata. The pinned
        // declaration remains in the revision even when its provider
        // is disabled, so ordinary blueprint/record reads cannot fail
        // and clients can choose the host-owned read-only fallback.
        if attributes
            .iter()
            .any(|attribute| attribute.extension_type.is_some())
        {
            let available_types = self.enabled_extension_attribute_types().await?;
            for attribute in &mut attributes {
                if let Some(metadata) = attribute.extension_type.as_mut()
                    && let Some(object) = metadata.as_object_mut()
                {
                    let field =
                        |name: &str| object.get(name).and_then(Value::as_str).map(str::to_owned);
                    let available = field("provider")
                        .zip(field("type"))
                        .zip(field("version"))
                        .zip(field("primitive"))
                        .is_some_and(|(((provider, type_id), version), primitive)| {
                            available_types.contains(&(provider, type_id, version, primitive))
                        });
                    object.insert("available".to_owned(), Value::Bool(available));
                }
            }
        }
        let table_path_attributes = self.table_path_attributes(&blueprint, &attributes).await?;
        let owner = self.blueprint_owner(&blueprint).await?;
        Ok(BlueprintWithAttributes {
            blueprint,
            attributes,
            table_path_attributes,
            owner,
        })
    }
}

/// The descriptions of the attributes a definition selects from its mixins,
/// by selected code, read from the exact included mixin revisions.
pub(super) async fn selected_descriptions<'e>(
    executor: impl sqlx::PgExecutor<'e>,
    workspace_id: Uuid,
    definition: &str,
) -> Result<HashMap<String, String>, RepositoryError> {
    let Ok(definition) = parse(definition) else {
        return Ok(HashMap::new());
    };
    let selections: Vec<(&str, &str, &str)> = definition
        .attributes
        .iter()
        .filter_map(|attribute| match attribute {
            AttributeDeclaration::Selection {
                code,
                include_alias,
                attribute_code,
                ..
            } => Some((
                code.as_str(),
                include_alias.as_str(),
                attribute_code.as_str(),
            )),
            _ => None,
        })
        .collect();
    if selections.is_empty() {
        return Ok(HashMap::new());
    }
    let (codes, versions): (Vec<&str>, Vec<i64>) = definition
        .includes
        .iter()
        .map(|include| (include.code.as_str(), include.version))
        .unzip();
    let mixins: Vec<(String, i64, String)> = sqlx::query_as(
        r#"SELECT b.code, b.version, b.definition FROM blueprints b
           JOIN UNNEST($2::text[], $3::bigint[]) AS include(code, version)
             ON include.code = b.code AND include.version = b.version
           WHERE b.workspace_id = $1 AND b.deleted_at IS NULL"#,
    )
    .bind(workspace_id)
    .bind(codes)
    .bind(versions)
    .fetch_all(executor)
    .await?;
    let mixin_descriptions: HashMap<(String, i64), HashMap<String, String>> = mixins
        .into_iter()
        .filter_map(|(code, version, source)| {
            let mixin = parse(&source).ok()?;
            let descriptions = mixin
                .attributes
                .into_iter()
                .filter_map(|attribute| match attribute {
                    AttributeDeclaration::Local(attribute) => {
                        let code = attribute.code;
                        attribute.description.map(|description| (code, description))
                    }
                    _ => None,
                })
                .collect();
            Some(((code, version), descriptions))
        })
        .collect();
    Ok(selections
        .into_iter()
        .filter_map(|(code, alias, attribute_code)| {
            let include = definition
                .includes
                .iter()
                .find(|include| include.alias == alias)?;
            let description = mixin_descriptions
                .get(&(include.code.clone(), include.version))?
                .get(attribute_code)?;
            Some((code.to_owned(), description.clone()))
        })
        .collect())
}

/// Fills in attribute descriptions from the revision's definition, where they
/// live, and for attributes selected from a mixin from that mixin's revision
/// (`selected`); a stored definition always parses.
pub(super) fn describe_attributes(
    definition: &str,
    attributes: &mut [Attribute],
    selected: &HashMap<String, String>,
) {
    let Ok(definition) = parse(definition) else {
        return;
    };
    let descriptions: HashMap<&str, &str> = definition
        .attributes
        .iter()
        .filter_map(|attribute| match attribute {
            AttributeDeclaration::Local(attribute) => attribute
                .description
                .as_deref()
                .map(|description| (attribute.code.as_str(), description)),
            _ => None,
        })
        .collect();
    for attribute in attributes {
        attribute.description = descriptions
            .get(attribute.code.as_str())
            .map(|description| (*description).to_owned())
            .or_else(|| selected.get(&attribute.code).cloned());
    }
}
