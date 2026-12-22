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
#[derive(Clone, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct IncomingRelationshipBlueprint {
    /// The linking blueprint's code.
    pub blueprint: String,
    /// Its relationships to the target blueprint, by code.
    pub fields: Vec<String>,
    /// The one of `fields` that an `owned_records` attribute of the target
    /// names as its `back_link`: the linking records are part of the
    /// target's, such as an order's lines. A reverse hop follows it even
    /// beside other relationships.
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

/// An `owned_records` attribute of a blueprint and the blueprint whose
/// records it owns, as its latest published revision.
pub(crate) struct OwnedLink {
    /// The `owned_records` attribute's code, such as `lines`.
    pub attribute: String,
    /// The owned blueprint.
    pub source: PathBlueprint,
    /// The owned blueprint's relationship back to the owner.
    pub back_link: String,
}

impl OwnedLink {
    /// The reverse hop into the owned records. They are part of the owner,
    /// whose readers read them too, so it never hides them from a reader
    /// who reaches them from a readable owner.
    pub(crate) fn hop(&self) -> ReverseHop {
        ReverseHop {
            blueprint_id: self.source.id,
            field: self.back_link.clone(),
            readable: true,
        }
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
    /// `selected_code`, as a reverse hop: an `owned_records` attribute of the
    /// searched blueprint, by code ignoring case, or else a published record
    /// blueprint, by its code or else its user-specified name (ignoring
    /// case), with a relationship to the searched blueprint. `None` when no
    /// blueprint has that code or name, or it has no such relationship, so
    /// the caller reports the part as unknown. Several relationships to the
    /// searched blueprint make the hop ambiguous, unless one of them is the
    /// `back_link` of an `owned_records` attribute of the searched blueprint,
    /// which the hop then follows; so does a name several blueprints share.
    ///
    /// The hop is readable when the reader may read every record of the
    /// linking blueprint, by the rule label paths follow, or when it reaches
    /// records that are part of the searched ones; otherwise it matches
    /// nothing.
    pub(crate) async fn resolve_reverse_hop(
        &self,
        selected_code: &str,
        path: &str,
        name: &str,
    ) -> Result<Option<ResolvedReverseHop>, RepositoryError> {
        let owned = self.owned_links(selected_code).await?;
        if let Some(position) = owned
            .iter()
            .position(|link| link.attribute.eq_ignore_ascii_case(name))
        {
            let link = owned.into_iter().nth(position).expect("found above");
            let hop = link.hop();
            return Ok(Some(ResolvedReverseHop {
                source: link.source,
                hop,
            }));
        }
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
        // Records that are part of the searched ones are reached through the
        // relationship that makes them so.
        let owning = owned
            .iter()
            .find(|link| link.source.code == source.code)
            .map(|link| link.back_link.as_str());
        let readable = self
            .actor_reads_blueprints(std::iter::once(&source.id))
            .await?;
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
            readable: readable || owning == Some(field.as_str()),
            field,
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
        let owned = self.owned_links(code).await?;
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
                    owned_by: owned
                        .iter()
                        .find(|link| link.source.code == source.code)
                        .map(|link| link.back_link.clone()),
                    blueprint: source.code,
                    fields,
                });
            }
        }
        Ok(incoming)
    }

    /// The `owned_records` attributes of the latest published revision of
    /// the blueprint `code`, each with the blueprint it owns, as its latest
    /// published revision. An attribute whose owned blueprint is not
    /// published, or whose `back_link` no longer links to `code`, is left
    /// out: it owns nothing yet.
    pub(crate) async fn owned_links(&self, code: &str) -> Result<Vec<OwnedLink>, RepositoryError> {
        let Some(owner) = self.latest_published_path_blueprint(code).await? else {
            return Ok(Vec::new());
        };
        let mut links = Vec::new();
        for attribute in owner.attributes.iter() {
            let (Some(owned_code), Some(back_link)) =
                (&attribute.owned_blueprint_code, &attribute.back_link)
            else {
                continue;
            };
            let Some(source) = self.latest_published_path_blueprint(owned_code).await? else {
                continue;
            };
            if !relationships_to(&source.attributes, code).any(|field| field == back_link) {
                continue;
            }
            links.push(OwnedLink {
                attribute: attribute.code.clone(),
                source,
                back_link: back_link.clone(),
            });
        }
        Ok(links)
    }
}
