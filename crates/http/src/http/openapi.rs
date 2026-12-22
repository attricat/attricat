//! The OpenAPI description of the member API.
//!
//! `aide` reads each documented route's handler signature: the extractors
//! describe the request and the return type describes the responses. Routes
//! added with a plain `.route(...)` are served but left out of the
//! description. `contracts/openapi.json` holds the generated document.

use aide::{
    OperationInput, OperationOutput,
    axum::ApiRouter,
    generate::GenContext,
    openapi::{MediaType, OpenApi, Operation, Response, StatusCode},
};
use axum::{
    Json, Router,
    response::{IntoResponse, Response as HttpResponse, Sse},
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use std::marker::PhantomData;

use super::{
    AppState,
    auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    error::{ApiError, ErrorBody},
    extractors::{ApiBytes, ApiJson, ApiPath, ApiQuery},
};

/// Where [`ApiPath`] leaves the schemas of unnamed path values until
/// [`document`] names them after the route's `{placeholders}`.
const PATH_VALUE_SCHEMAS: &str = "x-path-value-schemas";
const EVENT_STREAM_MEDIA_TYPE: &str = "text/event-stream";
const EVENT_STREAM_DESCRIPTION: &str = "Server-sent events, sent until the client disconnects.";

/// Declares a JSON response type with a fixed success status.
macro_rules! json_response {
    ($(#[$meta:meta])* $name:ident => $status:ident) => {
        $(#[$meta])*
        pub(super) struct $name<T>(pub T);

        impl<T: Serialize> IntoResponse for $name<T> {
            fn into_response(self) -> HttpResponse {
                (axum::http::StatusCode::$status, Json(self.0)).into_response()
            }
        }

        impl<T: JsonSchema> OperationOutput for $name<T> {
            type Inner = T;

            fn operation_response(
                ctx: &mut GenContext,
                operation: &mut Operation,
            ) -> Option<Response> {
                Json::<T>::operation_response(ctx, operation)
            }

            fn inferred_responses(
                ctx: &mut GenContext,
                operation: &mut Operation,
            ) -> Vec<(Option<StatusCode>, Response)> {
                let status = StatusCode::Code(axum::http::StatusCode::$status.as_u16());
                Self::operation_response(ctx, operation)
                    .map(|response| vec![(Some(status), response)])
                    .unwrap_or_default()
            }
        }
    };
}

json_response! {
    /// A `201 Created` response with a JSON body.
    Created => CREATED
}
json_response! {
    /// A `202 Accepted` response with a JSON body, for work that continues
    /// after the response.
    Accepted => ACCEPTED
}

/// The routes alone, for serving; the description is dropped.
pub(super) fn routes_without_description(routes: ApiRouter<AppState>) -> Router<AppState> {
    routes.finish_api(&mut OpenApi::default())
}

/// The documented status of a [`JsonResponse`] unless it names another.
const OK: u16 = 200;
/// Documented status of a [`JsonResponse`] that creates a resource.
pub(super) const CREATED: u16 = 201;
/// Documented status of a [`JsonResponse`] whose work continues afterwards.
pub(super) const ACCEPTED: u16 = 202;

/// A JSON response assembled by hand, for extra headers or a cached or
/// size-checked body, described as the `T` it serializes with `STATUS`.
pub(super) struct JsonResponse<T, const STATUS: u16 = OK>(HttpResponse, PhantomData<fn() -> T>);

impl<T, const STATUS: u16> JsonResponse<T, STATUS> {
    /// Describes `response`, whose own status is sent as it is. Where a
    /// handler answers with more than one success status, `STATUS` documents
    /// the one that reports new work.
    pub(super) fn new(response: HttpResponse) -> Self {
        Self(response, PhantomData)
    }

    /// Sends and documents the response with `NEW_STATUS`.
    pub(super) fn with_status<const NEW_STATUS: u16>(mut self) -> JsonResponse<T, NEW_STATUS> {
        *self.0.status_mut() =
            axum::http::StatusCode::from_u16(NEW_STATUS).expect("a valid response status");
        JsonResponse(self.0, PhantomData)
    }
}

impl<T, const STATUS: u16> IntoResponse for JsonResponse<T, STATUS> {
    fn into_response(self) -> HttpResponse {
        self.0
    }
}

impl<T: JsonSchema, const STATUS: u16> OperationOutput for JsonResponse<T, STATUS> {
    type Inner = T;

    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Response> {
        Json::<T>::operation_response(ctx, operation)
    }

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<StatusCode>, Response)> {
        Self::operation_response(ctx, operation)
            .map(|response| vec![(Some(StatusCode::Code(STATUS)), response)])
            .unwrap_or_default()
    }
}

/// Declares a hand-built response type documented with a fixed status and,
/// when it has a body, the media type of that body.
macro_rules! raw_response {
    ($(#[$meta:meta])* $name:ident => $status:ident, $description:expr, $media_type:expr) => {
        $(#[$meta])*
        pub(super) struct $name(pub HttpResponse);

        impl IntoResponse for $name {
            fn into_response(self) -> HttpResponse {
                self.0
            }
        }

        impl OperationOutput for $name {
            type Inner = Self;

            fn operation_response(_: &mut GenContext, _: &mut Operation) -> Option<Response> {
                let media_type: Option<&str> = $media_type;
                Some(Response {
                    description: $description.to_owned(),
                    content: media_type
                        .map(|media_type| (media_type.to_owned(), MediaType::default()))
                        .into_iter()
                        .collect(),
                    ..Response::default()
                })
            }

            fn inferred_responses(
                ctx: &mut GenContext,
                operation: &mut Operation,
            ) -> Vec<(Option<StatusCode>, Response)> {
                let status = StatusCode::Code(axum::http::StatusCode::$status.as_u16());
                Self::operation_response(ctx, operation)
                    .map(|response| vec![(Some(status), response)])
                    .unwrap_or_default()
            }
        }
    };
}

raw_response! {
    /// A file or other non-JSON body; its media type depends on the content.
    FileResponse => OK, "The content, with its own media type.", Some("*/*")
}
raw_response! {
    /// A redirect back into the web app.
    RedirectResponse => SEE_OTHER, "A redirect to the web app.", None
}
raw_response! {
    /// A `204` that also sets or clears cookies.
    EmptyResponse => NO_CONTENT, "Done; the response has no body.", None
}
raw_response! {
    /// A `202` without a body, for work that continues after the response.
    AcceptedResponse => ACCEPTED, "Accepted; the work continues after the response.", None
}

/// A `text/event-stream` response.
pub(super) struct EventStream<S>(pub Sse<S>);

impl<S> IntoResponse for EventStream<S>
where
    Sse<S>: IntoResponse,
{
    fn into_response(self) -> HttpResponse {
        self.0.into_response()
    }
}

impl<S> OperationOutput for EventStream<S> {
    type Inner = Self;

    fn operation_response(_: &mut GenContext, _: &mut Operation) -> Option<Response> {
        Some(Response {
            description: EVENT_STREAM_DESCRIPTION.to_owned(),
            content: [(EVENT_STREAM_MEDIA_TYPE.to_owned(), MediaType::default())]
                .into_iter()
                .collect(),
            ..Response::default()
        })
    }

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<StatusCode>, Response)> {
        let ok = StatusCode::Code(axum::http::StatusCode::OK.as_u16());
        Self::operation_response(ctx, operation)
            .map(|response| vec![(Some(ok), response)])
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod document;
#[cfg(test)]
mod prose;

// These extractors read the session, not a documented part of the request.
impl OperationInput for AuthenticatedPrincipal {}
impl OperationInput for ActiveWorkspace {}
impl OperationInput for AuthenticatedSession {}
impl OperationInput for ScopedRepository {}

impl OperationInput for ApiBytes {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        bytes::Bytes::operation_input(ctx, operation);
    }
}

// The `Api*` extractors take the same input as the axum ones they wrap, but
// reject with the error envelope, which `ApiError` documents.
impl<T: JsonSchema> OperationInput for ApiJson<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        Json::<T>::operation_input(ctx, operation);
    }
}

/// A struct names its own parameters. A single value or a tuple does not, so
/// its schemas wait in [`PATH_VALUE_SCHEMAS`] for the route's placeholders.
impl<T: JsonSchema> OperationInput for ApiPath<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        let schema = ctx.schema.subschema_for::<T>();
        let resolved = ctx.resolve_schema(&schema);
        if resolved.get("properties").is_some() {
            axum::extract::Path::<T>::operation_input(ctx, operation);
            return;
        }
        let values = match resolved.get("prefixItems") {
            Some(Value::Array(values)) => values.clone(),
            _ => vec![schema.to_value()],
        };
        operation
            .extensions
            .insert(PATH_VALUE_SCHEMAS.to_owned(), Value::Array(values));
    }
}

impl<T: JsonSchema> OperationInput for ApiQuery<T> {
    fn operation_input(ctx: &mut GenContext, operation: &mut Operation) {
        axum::extract::Query::<T>::operation_input(ctx, operation);
    }
}

/// Every failure shares one envelope, documented as the default response.
impl OperationOutput for ApiError {
    type Inner = Self;

    fn operation_response(ctx: &mut GenContext, operation: &mut Operation) -> Option<Response> {
        Json::<ErrorBody<'static>>::operation_response(ctx, operation)
    }

    fn inferred_responses(
        ctx: &mut GenContext,
        operation: &mut Operation,
    ) -> Vec<(Option<StatusCode>, Response)> {
        Self::operation_response(ctx, operation)
            .map(|response| vec![(None, response)])
            .unwrap_or_default()
    }
}
