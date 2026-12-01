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

impl AttricatRepository {
    /// Resolves `name`, the first part of `path` on the blueprint
    /// `selected_code`, as a reverse hop: a published record blueprint, by
    /// its code or else its user-specified name (ignoring case), with a
    /// relationship to the searched blueprint. `None` when no blueprint has
    /// that code or name, or it has no such relationship, so the caller
    /// reports the part as unknown. Several relationships to the searched
    /// blueprint make the hop ambiguous, and so does a name several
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
        let field = match relationships.as_slice() {
            [] => return Ok(None),
            [field] => field.clone(),
            // A reader who can't read the linking records learns nothing of
            // their relationships: the hop simply matches nothing for them.
            [field, ..] if !readable => field.clone(),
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
                    blueprint: source.code,
                    fields,
                });
            }
        }
        Ok(incoming)
    }
}
