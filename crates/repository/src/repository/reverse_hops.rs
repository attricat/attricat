//! Reverse hops: the first part of a search or filter path that names a
//! blueprint whose records link to the searched ones, such as `order_line`
//! in `order_line.item:widget` searched on orders. See
//! `docs/relationship-aware-search.md`.

use attricat_domain::value_type::ValueType;

use super::relationship_paths::PathBlueprint;
use super::{AttricatRepository, RepositoryError, ReverseHop};

/// A reverse hop and the blueprint its path continues from.
pub(crate) struct ResolvedReverseHop {
    /// The linking blueprint, as its latest published revision.
    pub source: PathBlueprint,
    pub hop: ReverseHop,
}

/// A blueprint whose relationships target another, as the Explorer offers it
/// for reverse hops.
#[derive(Clone, Debug, serde::Serialize)]
pub struct IncomingRelationshipBlueprint {
    /// The linking blueprint's code.
    pub blueprint: String,
    /// Its relationships to the target blueprint, by code.
    pub fields: Vec<String>,
    /// The one of `fields` that is `owned_by_target`, when exactly one is:
    /// the linking records are part of the target's, such as an order's
    /// lines. A reverse hop follows it even beside other relationships.
    pub owned_by: Option<String>,
}

/// The relationships of `attributes` that declare `target` among their
/// targets. A relationship to any blueprint names none, so it is not one.
fn relationships_to<'a>(
    attributes: &'a [attricat_domain::model::Attribute],
    target: &'a str,
) -> impl Iterator<Item = &'a str> {
    attributes
        .iter()
        .filter(|attribute| attribute.value_type == ValueType::Relationship)
        .filter(move |attribute| {
            attribute
                .declared_target_codes()
                .iter()
                .any(|code| code == target)
        })
        .map(|attribute| attribute.code.as_str())
}

/// The relationship of `attributes` through which their records are part of
/// records of `target` (`owned_by_target`), when exactly one is.
pub(crate) fn owning_relationship<'a>(
    attributes: &'a [attricat_domain::model::Attribute],
    target: &str,
) -> Option<&'a str> {
    let mut owning = attributes
        .iter()
        .filter(|attribute| attribute.owned_by_target)
        .map(|attribute| attribute.code.as_str())
        .filter(|code| relationships_to(attributes, target).any(|field| field == *code));
    match (owning.next(), owning.next()) {
        (Some(code), None) => Some(code),
        _ => None,
    }
}

/// The relationships of `owned`, a blueprint whose records are part of
/// records of `target`, that lead to what those records contain: all but the
/// ones back to `target`, the owning one among them.
pub(crate) fn contained_relationships<'a>(
    owned: &'a PathBlueprint,
    target: &'a str,
) -> impl Iterator<Item = &'a attricat_domain::model::Attribute> {
    owned
        .attributes
        .iter()
        .filter(|attribute| attribute.value_type == ValueType::Relationship)
        .filter(move |attribute| {
            !attribute
                .declared_target_codes()
                .iter()
                .any(|code| code == target)
        })
}

impl AttricatRepository {
    /// Resolves `name`, the first part of `path` on the blueprint
    /// `selected_code`, as a reverse hop: a published record blueprint, by
    /// its code or else its user-specified name (ignoring case), with a
    /// relationship to the searched blueprint. `None` when no blueprint has
    /// that code or name, or it has no such relationship, so the caller
    /// reports the part as unknown. Several relationships to the searched
    /// blueprint make the hop ambiguous, unless exactly one of them is
    /// `owned_by_target`, which the hop then follows; so does a name several
    /// blueprints share.
    ///
    /// The hop is readable when the reader may read every record of the
    /// linking blueprint, by the rule label paths follow; otherwise it
    /// matches nothing.
    pub(crate) async fn resolve_reverse_hop(
        &self,
        selected_code: &str,
        path: &str,
        name: &str,
    ) -> Result<Option<ResolvedReverseHop>, RepositoryError> {
        // Each blueprint by its latest published revision, so an old name
        // neither finds it nor makes another ambiguous.
        let candidates: Vec<(String, bool)> = sqlx::query_as(
            r#"SELECT code, lower(code) = lower($2)
               FROM (SELECT DISTINCT ON (id) code, name
                     FROM blueprints
                     WHERE workspace_id = $1 AND kind = 'record' AND status = 'published'
                       AND deleted_at IS NULL
                     ORDER BY id, version DESC) latest
               WHERE lower(code) = lower($2) OR lower(name) = lower($2)"#,
        )
        .bind(self.workspace_id.0)
        .bind(name)
        .fetch_all(&self.pool)
        .await?;
        let code = match candidates.iter().find(|(_, by_code)| *by_code) {
            Some((code, _)) => code.clone(),
            None => match candidates.as_slice() {
                [] => return Ok(None),
                [(code, _)] => code.clone(),
                _ => {
                    return Err(RepositoryError::InvalidSearchQuery(format!(
                        "blueprint name '{name}' is ambiguous; use its code"
                    )));
                }
            },
        };
        let Some(source) = self.latest_published_path_blueprint(&code).await? else {
            return Ok(None);
        };
        let relationships: Vec<String> = relationships_to(&source.attributes, selected_code)
            .map(str::to_owned)
            .collect();
        let readable = self
            .actor_reads_blueprints(std::iter::once(&source.id))
            .await?;
        // Records that are part of the searched ones are reached through the
        // relationship that makes them so.
        let owning = owning_relationship(&source.attributes, selected_code);
        let field = match (relationships.as_slice(), owning) {
            ([], _) => return Ok(None),
            ([field], _) => field.clone(),
            (_, Some(owning)) => owning.to_owned(),
            // A reader who can't read the linking records learns nothing of
            // their relationships: the hop simply matches nothing for them.
            ([field, ..], None) if !readable => field.clone(),
            _ => {
                return Err(RepositoryError::AmbiguousReverseRelationship {
                    path: path.to_owned(),
                    blueprint: source.code.clone(),
                    target: selected_code.to_owned(),
                    relationships,
                });
            }
        };
        let hop = ReverseHop {
            blueprint_id: source.id,
            field,
            readable,
        };
        Ok(Some(ResolvedReverseHop { source, hop }))
    }

    /// The published record blueprints with relationships to the blueprint
    /// `code`, by code, each with those relationships: the reverse hops a
    /// search of `code` can start with. A blueprint with several is listed
    /// too, so a client can say why it can't follow it.
    pub async fn incoming_relationship_blueprints(
        &self,
        code: &str,
    ) -> Result<Vec<IncomingRelationshipBlueprint>, RepositoryError> {
        let mut blueprints = self.list_record_blueprints(false).await?;
        blueprints.sort_by(|left, right| left.code.cmp(&right.code));
        let mut incoming = Vec::new();
        for blueprint in blueprints {
            if blueprint.code == code {
                continue;
            }
            let Some(source) = self
                .latest_published_path_blueprint(&blueprint.code)
                .await?
            else {
                continue;
            };
            let fields: Vec<String> = relationships_to(&source.attributes, code)
                .map(str::to_owned)
                .collect();
            if !fields.is_empty() {
                incoming.push(IncomingRelationshipBlueprint {
                    owned_by: owning_relationship(&source.attributes, code).map(str::to_owned),
                    blueprint: source.code,
                    fields,
                });
            }
        }
        Ok(incoming)
    }

    /// The published record blueprints whose records are part of records of
    /// `code` through one `owned_by_target` relationship, such as an order's
    /// lines, by code, as their latest published revisions. The blueprint
    /// itself is left out.
    pub(crate) async fn owned_record_blueprints(
        &self,
        code: &str,
    ) -> Result<Vec<PathBlueprint>, RepositoryError> {
        let candidates: Vec<String> = sqlx::query_scalar(
            r#"SELECT latest.code
               FROM (SELECT DISTINCT ON (id) id, version, code
                     FROM blueprints
                     WHERE workspace_id = $1 AND kind = 'record' AND status = 'published'
                       AND deleted_at IS NULL
                     ORDER BY id, version DESC) latest
               WHERE latest.code <> $2
                 AND EXISTS (SELECT 1 FROM attributes a
                             WHERE a.workspace_id = $1 AND a.blueprint_id = latest.id
                               AND a.blueprint_version = latest.version
                               AND a.owned_by_target AND a.deleted_at IS NULL)
               ORDER BY latest.code"#,
        )
        .bind(self.workspace_id.0)
        .bind(code)
        .fetch_all(&self.pool)
        .await?;
        let mut owned = Vec::new();
        for candidate in candidates {
            if let Some(source) = self.latest_published_path_blueprint(&candidate).await?
                && owning_relationship(&source.attributes, code).is_some()
            {
                owned.push(source);
            }
        }
        Ok(owned)
    }
}
