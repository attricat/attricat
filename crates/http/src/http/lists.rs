//! The one shape of a list. Every list answers `{"items": [...]}`. A list
//! that comes in pages also answers `next_cursor`, which is `null` on the
//! last page, and takes it back as `cursor` to continue; where the caller
//! chooses the page size, that is `limit`. A cursor is opaque to clients: it
//! encodes where the handler's own ordering continues.

use aide::{OperationOutput, generate::GenContext, openapi::Operation};
use axum::{
    Json,
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Utc};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::borrow::Cow;
use uuid::Uuid;

use super::error::ApiError;

const MAX_LIMIT: i64 = 500;
const LIST_SCHEMA_SUFFIX: &str = "List";
const PAGE_SCHEMA_SUFFIX: &str = "Page";
const NEXT_CURSOR_DESCRIPTION: &str =
    "Pass it back as `cursor` for the next page; `null` on the last page.";
/// Deep OFFSET scans cost linear work, so every offset-ordered list stops here.
pub(super) const MAX_OFFSET: i64 = 10_000;

/// A list that is returned whole.
#[derive(Serialize)]
pub(super) struct Items<T> {
    pub items: Vec<T>,
}

/// Named after its items, so every list has its own schema.
impl<T: JsonSchema> JsonSchema for Items<T> {
    fn schema_name() -> Cow<'static, str> {
        format!("{}{LIST_SCHEMA_SUFFIX}", T::schema_name()).into()
    }

    fn schema_id() -> Cow<'static, str> {
        format!("{}::Items<{}>", module_path!(), T::schema_id()).into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "required": ["items"],
            "properties": {
                "items": {"type": "array", "items": generator.subschema_for::<T>()},
            },
        })
    }
}

/// Answers a whole list as `{"items": [...]}`.
pub(super) struct List<T>(pub Vec<T>);

impl<T: Serialize> IntoResponse for List<T> {
    fn into_response(self) -> Response {
        Json(Items { items: self.0 }).into_response()
    }
}

impl<T: JsonSchema + Serialize> OperationOutput for List<T> {
    type Inner = Items<T>;

    fn operation_response(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Option<aide::openapi::Response> {
        Json::<Items<T>>::operation_response(ctx, operation)
    }

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<aide::openapi::StatusCode>, aide::openapi::Response)> {
        Json::<Items<T>>::inferred_responses(ctx, operation)
    }
}

/// One page of a list.
#[derive(Serialize)]
pub(super) struct Page<T> {
    pub items: Vec<T>,
    /// Pass it back as `cursor` for the next page; `null` on the last page.
    pub next_cursor: Option<String>,
}

/// Named after its items, so every page has its own schema.
impl<T: JsonSchema> JsonSchema for Page<T> {
    fn schema_name() -> Cow<'static, str> {
        format!("{}{PAGE_SCHEMA_SUFFIX}", T::schema_name()).into()
    }

    fn schema_id() -> Cow<'static, str> {
        format!("{}::Page<{}>", module_path!(), T::schema_id()).into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "required": ["items", "next_cursor"],
            "properties": {
                "items": {"type": "array", "items": generator.subschema_for::<T>()},
                "next_cursor": {
                    "type": ["string", "null"],
                    "description": NEXT_CURSOR_DESCRIPTION,
                },
            },
        })
    }
}

impl<T> Page<T> {
    /// Builds a page from up to `size + 1` rows fetched for it: the extra row
    /// only shows that another page follows, which continues after the
    /// `position` of the last row kept.
    pub fn from_rows<P: Serialize>(
        mut rows: Vec<T>,
        size: usize,
        position: impl Fn(&T) -> P,
    ) -> Self {
        let has_more = rows.len() > size;
        rows.truncate(size);
        Self::continued(rows, has_more, position)
    }

    /// A page of exactly these rows, continuing after the last when
    /// `has_more`.
    pub fn continued<P: Serialize>(
        rows: Vec<T>,
        has_more: bool,
        position: impl Fn(&T) -> P,
    ) -> Self {
        let next_cursor = rows
            .last()
            .filter(|_| has_more)
            .map(|last| cursor(&position(last)));
        Self {
            items: rows,
            next_cursor,
        }
    }

    pub fn map<U>(self, f: impl FnMut(T) -> U) -> Page<U> {
        Page {
            items: self.items.into_iter().map(f).collect(),
            next_cursor: self.next_cursor,
        }
    }
}

/// Encodes where a list continues.
pub(super) fn cursor<P: Serialize>(position: &P) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(position).expect("a cursor position serializes"))
}

/// Reads back a position [`cursor`] encoded, for this list.
pub(super) fn position<P: DeserializeOwned>(cursor: Option<&str>) -> Result<Option<P>, ApiError> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    URL_SAFE_NO_PAD
        .decode(cursor)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .map(Some)
        .ok_or_else(|| ApiError::invalid_input("cursor is not one this list returned".to_owned()))
}

/// Continues a list from the cursor of its previous page.
#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct PageQuery {
    /// The `next_cursor` of the previous page.
    cursor: Option<String>,
}

impl PageQuery {
    /// The timestamp and ID a newest-first list continues before.
    pub fn before(&self) -> Result<Option<(DateTime<Utc>, Uuid)>, ApiError> {
        position(self.cursor.as_deref())
    }
}

/// The key of a handler delivery: when it changed, its event, extension and
/// handler.
pub(super) type HandlerPosition = (DateTime<Utc>, Uuid, String, String);

/// `limit` and `cursor` of a list ordered by offset. Omitting both returns
/// the first [`MAX_LIMIT`] items, so a growing table never produces an
/// unbounded response.
#[derive(Clone, Default, Deserialize, JsonSchema)]
pub(super) struct OffsetQuery {
    /// How many items to return.
    limit: Option<i64>,
    /// The `next_cursor` of the previous page.
    cursor: Option<String>,
}

impl OffsetQuery {
    pub(super) fn new(limit: Option<i64>, cursor: Option<String>) -> Self {
        Self { limit, cursor }
    }

    /// The `(limit, offset)` to read, with a `limit` of at most
    /// [`MAX_LIMIT`] that defaults to it.
    pub(super) fn bounds(&self) -> Result<(i64, i64), ApiError> {
        self.bounds_within(MAX_LIMIT, MAX_LIMIT)
    }

    /// The `(limit, offset)` to read: `limit` defaults to `default` and is
    /// at most `max`; the offset stops at [`MAX_OFFSET`].
    pub(super) fn bounds_within(&self, default: i64, max: i64) -> Result<(i64, i64), ApiError> {
        let limit = self.limit.unwrap_or(default);
        let offset = position::<i64>(self.cursor.as_deref())?.unwrap_or(0);
        if !(1..=max).contains(&limit) {
            return Err(ApiError::invalid_input(format!("limit must be 1-{max}")));
        }
        if !(0..=MAX_OFFSET).contains(&offset) {
            return Err(ApiError::invalid_input(
                "cursor is not one this list returned".to_owned(),
            ));
        }
        Ok((limit, offset))
    }
}

/// The page read at `(limit, offset)`; it continues while more items follow
/// within [`MAX_OFFSET`].
pub(super) fn offset_page<T>(
    (items, has_more): (Vec<T>, bool),
    (limit, offset): (i64, i64),
) -> Page<T> {
    let next_cursor = has_more
        .then_some(offset + limit)
        .filter(|next| *next <= MAX_OFFSET)
        .map(|next| cursor(&next));
    Page { items, next_cursor }
}

/// The page read at `(limit, offset)` by a query that does not say whether
/// more follow: a full page continues, so the last page may be empty.
pub(super) fn full_offset_page<T>(items: Vec<T>, (limit, offset): (i64, i64)) -> Page<T> {
    let has_more = i64::try_from(items.len()).is_ok_and(|read| read == limit);
    offset_page((items, has_more), (limit, offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_continues_after_its_last_kept_row() {
        let page = Page::from_rows(vec![1, 2, 3], 2, |row| *row);
        assert_eq!(page.items, vec![1, 2]);
        assert_eq!(
            position::<i32>(page.next_cursor.as_deref()).unwrap(),
            Some(2)
        );
        let last = Page::from_rows(vec![1, 2], 2, |row| *row);
        assert_eq!((last.items, last.next_cursor), (vec![1, 2], None));
    }

    #[test]
    fn a_cursor_from_another_list_is_refused() {
        assert!(position::<i64>(None).unwrap().is_none());
        assert!(position::<i64>(Some("not a cursor")).is_err());
        let of_keyset_list = cursor(&(Utc::now(), Uuid::nil()));
        assert!(position::<i64>(Some(&of_keyset_list)).is_err());
    }

    #[test]
    fn offset_lists_are_bounded() {
        assert_eq!(OffsetQuery::default().bounds().unwrap(), (MAX_LIMIT, 0));
        let second = OffsetQuery::new(Some(10), Some(cursor(&20_i64)));
        assert_eq!(second.bounds().unwrap(), (10, 20));
        for (limit, offset) in [(0, 0), (MAX_LIMIT + 1, 0), (1, -1), (1, MAX_OFFSET + 1)] {
            assert!(
                OffsetQuery::new(Some(limit), Some(cursor(&offset)))
                    .bounds()
                    .is_err()
            );
        }
    }

    #[test]
    fn an_offset_page_stops_at_the_deepest_offset() {
        let next = |has_more, at| offset_page((vec![0], has_more), at).next_cursor;
        assert_eq!(
            position::<i64>(next(true, (10, 20)).as_deref()).unwrap(),
            Some(30)
        );
        assert_eq!(next(false, (10, 20)), None);
        assert_eq!(next(true, (10, MAX_OFFSET)), None);
    }
}
