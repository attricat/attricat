//! S3-compatible object storage boundary.
//!
//! Object keys are intentionally opaque to this module's callers. HTTP and
//! domain code must never expose them to clients.

use std::{
    borrow::Cow,
    collections::BTreeMap,
    path::Path,
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering},
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::{Stream, StreamExt, TryStreamExt};
use http::{HeaderValue, header};
use s3::{Bucket, Region, creds::Credentials, error::S3Error, serde_types::Part};
use secrecy::{ExposeSecret, SecretString};
use thiserror::Error;
use tokio::{io::AsyncReadExt, sync::Mutex, time::timeout};
use url::Url;

const UPLOAD_OPERATION: &str = "upload";
const DOWNLOAD_OPERATION: &str = "download";
const DELETE_OPERATION: &str = "delete";
const MULTIPART_OPERATION: &str = "multipart upload";
const READINESS_OPERATION: &str = "readiness";

/// What S3 assumes for an object stored without a content type.
const DEFAULT_CONTENT_TYPE: &str = "application/octet-stream";

/// Size of each multipart upload part. A file smaller than one part uploads in
/// a single request. S3 requires every part but the last to be at least 5 MiB.
const MULTIPART_PART_SIZE: usize = 8 * 1024 * 1024;

/// Configuration required to connect to an S3-compatible object store.
///
/// All values are deployment configuration. In particular, credentials are not
/// inferred from the ambient AWS environment so a missing deployment setting
/// cannot silently select a different account or bucket. The secret access
/// key arrives separately because it is read from a secret file, not a
/// setting.
#[derive(Clone)]
pub struct StorageConfig {
    endpoint: Url,
    region: String,
    bucket: String,
    access_key_id: String,
    secret_access_key: SecretString,
    force_path_style: bool,
    upload_timeout: Duration,
    download_timeout: Duration,
}

/// Virtual-hosted buckets, which AWS and most hosted services use.
const DEFAULT_FORCE_PATH_STYLE: bool = false;
/// How long one upload or download request may take.
const DEFAULT_TRANSFER_TIMEOUT: Duration = Duration::from_secs(30);

impl StorageConfig {
    pub fn from_values(
        get: impl Fn(&str) -> Option<String>,
        secret_access_key: Option<SecretString>,
    ) -> Result<Self, StorageConfigError> {
        let endpoint = required(&get, "S3_ENDPOINT")?;
        let endpoint = Url::parse(&endpoint).map_err(|_| StorageConfigError::InvalidEndpoint)?;
        if !matches!(endpoint.scheme(), "http" | "https") || endpoint.host_str().is_none() {
            return Err(StorageConfigError::InvalidEndpoint);
        }

        let region = required(&get, "S3_REGION")?;
        let bucket = required(&get, "S3_BUCKET")?;
        let access_key_id = required(&get, "S3_ACCESS_KEY_ID")?;
        let secret_access_key =
            secret_access_key.ok_or(StorageConfigError::MissingSecret("s3_secret_access_key"))?;
        let force_path_style = optional(&get, "S3_FORCE_PATH_STYLE")
            .map_or(Ok(DEFAULT_FORCE_PATH_STYLE), |value| value.parse())
            .map_err(|_| StorageConfigError::InvalidBoolean("S3_FORCE_PATH_STYLE"))?;
        let upload_timeout = timeout_setting(&get, "S3_UPLOAD_TIMEOUT_SECONDS")?;
        let download_timeout = timeout_setting(&get, "S3_DOWNLOAD_TIMEOUT_SECONDS")?;

        Ok(Self {
            endpoint,
            region,
            bucket,
            access_key_id,
            secret_access_key,
            force_path_style,
            upload_timeout,
            download_timeout,
        })
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }
}

fn required(
    get: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<String, StorageConfigError> {
    optional(get, name).ok_or(StorageConfigError::Missing(name))
}

/// An empty value counts as unset.
fn optional(get: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    get(name)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn timeout_setting(
    get: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<Duration, StorageConfigError> {
    let Some(value) = optional(get, name) else {
        return Ok(DEFAULT_TRANSFER_TIMEOUT);
    };
    let seconds = value
        .parse::<u64>()
        .map_err(|_| StorageConfigError::InvalidTimeout(name))?;
    if seconds == 0 {
        return Err(StorageConfigError::InvalidTimeout(name));
    }
    Ok(Duration::from_secs(seconds))
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum StorageConfigError {
    #[error("{0} must be set")]
    Missing(&'static str),
    #[error("the {0} secret must be provided")]
    MissingSecret(&'static str),
    #[error("S3_ENDPOINT must be an absolute HTTP or HTTPS URL")]
    InvalidEndpoint,
    #[error("{0} must be `true` or `false`")]
    InvalidBoolean(&'static str),
    #[error("{0} must be a positive number of seconds")]
    InvalidTimeout(&'static str),
}

/// An object returned by the storage boundary. Object metadata is deliberately
/// small; file metadata belongs to the catalog database, not provider headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredObject {
    pub bytes: Bytes,
    pub content_type: Option<String>,
}

pub(crate) type ObjectByteStream =
    Pin<Box<dyn Stream<Item = Result<Bytes, ObjectStoreError>> + Send>>;

/// A provider response whose bytes remain streamed until the HTTP consumer
/// writes them to the client.
pub struct StoredObjectStream {
    pub stream: ObjectByteStream,
    pub content_type: Option<String>,
}

#[derive(Debug, Error)]
pub enum ObjectStoreError {
    #[error("object was not found in storage")]
    NotFound,
    #[error("object storage is unavailable")]
    Unavailable,
    /// The endpoint's TLS certificate failed verification. Only the readiness
    /// check tells it apart; other operations report `Unavailable`.
    #[error("the object storage TLS certificate is not trusted")]
    UntrustedCertificate,
    #[error("object storage {0} timed out")]
    TimedOut(&'static str),
    #[error("object storage {0} failed")]
    Operation(&'static str),
}

/// Provider-neutral object storage operations used by file services.
#[async_trait]
pub trait ObjectStore: Send + Sync {
    async fn put(&self, key: &str, object: StoredObject) -> Result<(), ObjectStoreError>;
    /// Upload a staged file without collecting it in the HTTP process.
    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        content_type: Option<&str>,
    ) -> Result<(), ObjectStoreError>;
    async fn get(&self, key: &str) -> Result<StoredObject, ObjectStoreError>;
    /// Fetch an object without materializing it in the API process.
    async fn get_stream(&self, key: &str) -> Result<StoredObjectStream, ObjectStoreError>;
    /// Fetch a requested range through the provider; callers never receive an object URL.
    async fn get_range(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<StoredObject, ObjectStoreError>;
    /// Fetch a requested range without materializing it in the API process.
    async fn get_range_stream(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<StoredObjectStream, ObjectStoreError>;
    async fn delete(&self, key: &str) -> Result<(), ObjectStoreError>;
    async fn readiness(&self) -> Result<(), ObjectStoreError>;

    /// Starts a multipart upload that callers fill one part at a time,
    /// possibly across processes, and returns its upload ID. Every part but
    /// the last must be at least [`MIN_MULTIPART_PART_BYTES`].
    async fn start_multipart(
        &self,
        _key: &str,
        _content_type: &str,
    ) -> Result<String, ObjectStoreError> {
        Err(ObjectStoreError::Operation(MULTIPART_OPERATION))
    }

    /// Uploads part `number` (from 1) and returns its entity tag, which
    /// [`ObjectStore::complete_multipart`] needs. Uploading a number again
    /// replaces that part.
    async fn put_part(
        &self,
        _key: &str,
        _upload_id: &str,
        _number: u32,
        _bytes: Bytes,
    ) -> Result<String, ObjectStoreError> {
        Err(ObjectStoreError::Operation(MULTIPART_OPERATION))
    }

    /// Joins `parts`, as `(number, entity tag)` in ascending order, into the
    /// object.
    async fn complete_multipart(
        &self,
        _key: &str,
        _upload_id: &str,
        _parts: &[(u32, String)],
    ) -> Result<(), ObjectStoreError> {
        Err(ObjectStoreError::Operation(MULTIPART_OPERATION))
    }

    /// Discards an unfinished upload and its parts.
    async fn abort_multipart(&self, _key: &str, _upload_id: &str) -> Result<(), ObjectStoreError> {
        Err(ObjectStoreError::Operation(MULTIPART_OPERATION))
    }
}

/// The smallest part S3 accepts in a multipart upload, except for the last.
pub const MIN_MULTIPART_PART_BYTES: usize = 5 * 1024 * 1024;

/// The most parts one S3 multipart upload may have.
pub const MAX_MULTIPART_PARTS: u32 = 10_000;

/// `rust-s3`-backed implementation for AWS S3 and compatible endpoints.
pub struct S3ObjectStore {
    bucket: Box<Bucket>,
    upload_timeout: Duration,
    download_timeout: Duration,
}

impl S3ObjectStore {
    pub fn new(config: StorageConfig) -> Result<Self, ObjectStoreError> {
        let region = Region::Custom {
            region: config.region,
            endpoint: config.endpoint.as_str().trim_end_matches('/').to_owned(),
        };
        let credentials = Credentials::new(
            Some(&config.access_key_id),
            Some(config.secret_access_key.expose_secret()),
            None,
            None,
            None,
        )
        .map_err(|_| ObjectStoreError::Unavailable)?;
        let mut bucket = Bucket::new(&config.bucket, region, credentials)
            .map_err(|_| ObjectStoreError::Unavailable)?;
        if config.force_path_style {
            bucket = bucket.with_path_style();
        }
        // The operations below bound each request and each streamed chunk
        // themselves; a whole-request deadline would cut off long downloads.
        bucket.set_request_timeout(None);
        Ok(Self {
            bucket,
            upload_timeout: config.upload_timeout,
            download_timeout: config.download_timeout,
        })
    }

    async fn send_upload<T>(
        &self,
        future: impl Future<Output = Result<T, S3Error>>,
    ) -> Result<T, ObjectStoreError> {
        let result = timeout(self.upload_timeout, future)
            .await
            .map_err(|_| ObjectStoreError::TimedOut(UPLOAD_OPERATION))
            .and_then(|result| result.map_err(|error| classify_error(error, UPLOAD_OPERATION)));
        record_operation(
            UPLOAD_OPERATION,
            if result.is_ok() { "success" } else { "failure" },
        );
        result
    }

    /// Uploads `file` as a multipart upload starting with `first_part`. Any
    /// failure after initiation aborts the upload, so no parts are left
    /// behind; an [`AbortOnDrop`] guard covers a dropped future.
    async fn put_multipart(
        &self,
        key: &str,
        file: &mut tokio::fs::File,
        first_part: Vec<u8>,
        content_type: &str,
    ) -> Result<(), ObjectStoreError> {
        let initiated = self
            .upload_step(self.bucket.initiate_multipart_upload(key, content_type))
            .await?;
        let mut guard = AbortOnDrop {
            bucket: self.bucket.clone(),
            key: key.to_owned(),
            upload_id: initiated.upload_id,
            timeout: self.upload_timeout,
            armed: true,
        };
        let upload_id = guard.upload_id.clone();
        let result = async {
            let mut parts = Vec::new();
            let mut chunk = first_part;
            while !chunk.is_empty() {
                let last = chunk.len() < MULTIPART_PART_SIZE;
                let part_number = u32::try_from(parts.len() + 1)
                    .map_err(|_| ObjectStoreError::Operation(UPLOAD_OPERATION))?;
                let part = self
                    .upload_step(self.bucket.put_multipart_chunk(
                        chunk,
                        key,
                        part_number,
                        &upload_id,
                        content_type,
                    ))
                    .await?;
                parts.push(Part {
                    part_number,
                    etag: part.etag,
                });
                chunk = if last {
                    Vec::new()
                } else {
                    read_part(file).await?
                };
            }
            self.upload_step(
                self.bucket
                    .complete_multipart_upload(key, &upload_id, parts),
            )
            .await
            .map(|_| ())
        }
        .await;
        guard.armed = false;
        if result.is_err() {
            // Best effort: a failed abort leaves the parts to the bucket's
            // lifecycle rules, and the upload error is what the caller needs.
            let _ = timeout(
                self.upload_timeout,
                self.bucket.abort_upload(key, &upload_id),
            )
            .await;
        }
        result
    }

    /// One request of a multipart upload, bounded by the upload timeout.
    async fn upload_step<T>(
        &self,
        future: impl Future<Output = Result<T, S3Error>>,
    ) -> Result<T, ObjectStoreError> {
        timeout(self.upload_timeout, future)
            .await
            .map_err(|_| ObjectStoreError::TimedOut(UPLOAD_OPERATION))?
            .map_err(|error| classify_error(error, UPLOAD_OPERATION))
    }

    /// The bucket handle for one download, carrying the `Range` header when a
    /// range is requested. The header is signed with the request.
    fn download_bucket(&self, range: Option<&str>) -> Result<Cow<'_, Bucket>, ObjectStoreError> {
        let Some(range) = range else {
            return Ok(Cow::Borrowed(&self.bucket));
        };
        let range = HeaderValue::from_str(range)
            .map_err(|_| ObjectStoreError::Operation(DOWNLOAD_OPERATION))?;
        let mut headers = self.bucket.extra_headers.clone();
        headers.insert(header::RANGE, range);
        self.bucket
            .with_extra_headers(headers)
            .map(Cow::Owned)
            .map_err(|_| ObjectStoreError::Operation(DOWNLOAD_OPERATION))
    }
}

/// Aborts a multipart upload whose future was dropped before it finished or
/// aborted the upload itself.
struct AbortOnDrop {
    bucket: Box<Bucket>,
    key: String,
    upload_id: String,
    timeout: Duration,
    armed: bool,
}

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let bucket = self.bucket.clone();
        let key = std::mem::take(&mut self.key);
        let upload_id = std::mem::take(&mut self.upload_id);
        let deadline = self.timeout;
        runtime.spawn(async move {
            let _ = timeout(deadline, bucket.abort_upload(&key, &upload_id)).await;
        });
    }
}

/// Reads up to [`MULTIPART_PART_SIZE`] bytes; fewer only at the end of `file`.
async fn read_part(file: &mut tokio::fs::File) -> Result<Vec<u8>, ObjectStoreError> {
    let mut part = Vec::with_capacity(MULTIPART_PART_SIZE);
    while part.len() < MULTIPART_PART_SIZE {
        let read = file
            .take((MULTIPART_PART_SIZE - part.len()) as u64)
            .read_to_end(&mut part)
            .await
            .map_err(|_| ObjectStoreError::Operation(UPLOAD_OPERATION))?;
        if read == 0 {
            break;
        }
    }
    Ok(part)
}

/// HTTP 404, which S3 answers for a missing key.
const HTTP_NOT_FOUND: u16 = 404;

/// The lowest status a provider answers when the fault is on its side.
const HTTP_SERVER_ERROR: u16 = 500;

/// Whether a request failed because the server's certificate was refused. The
/// TLS error sits inside an [`std::io::Error`], whose `source` skips over it.
fn is_certificate_error(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(error) = current {
        if matches!(
            error.downcast_ref(),
            Some(rustls::Error::InvalidCertificate(_))
        ) {
            return true;
        }
        current = match error
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
        {
            Some(inner) => Some(inner),
            None => error.source(),
        };
    }
    false
}

/// An outage is `Unavailable` whether the store hangs, refuses connections, or
/// answers with a server error, so clients can tell they may retry.
fn classify_error(error: S3Error, operation: &'static str) -> ObjectStoreError {
    match error {
        S3Error::Reqwest(_) => ObjectStoreError::Unavailable,
        S3Error::HttpFailWithBody(status, _) if status >= HTTP_SERVER_ERROR => {
            ObjectStoreError::Unavailable
        }
        _ => ObjectStoreError::Operation(operation),
    }
}

fn classify_download_error(error: S3Error) -> ObjectStoreError {
    match error {
        S3Error::HttpFailWithBody(HTTP_NOT_FOUND, _) => ObjectStoreError::NotFound,
        error => classify_error(error, DOWNLOAD_OPERATION),
    }
}

/// Read at most `expected_size + 1` bytes. Callers compare the returned exact size and
/// digest; the extra byte makes oversized replacement objects observable without an
/// unbounded provider body collection.
pub async fn get_object_for_integrity(
    store: &dyn ObjectStore,
    key: &str,
    expected_size: usize,
) -> Result<StoredObject, ObjectStoreError> {
    let local_limit = expected_size
        .checked_add(1)
        .ok_or(ObjectStoreError::Operation(DOWNLOAD_OPERATION))?;
    let range = format!("bytes=0-{expected_size}");
    let StoredObjectStream {
        mut stream,
        content_type,
    } = store.get_range_stream(key, Some(&range)).await?;
    let mut bytes = Vec::with_capacity(local_limit);
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        let remaining = local_limit - bytes.len();
        if chunk.len() >= remaining {
            bytes.extend_from_slice(&chunk[..remaining]);
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(StoredObject {
        bytes: Bytes::from(bytes),
        content_type,
    })
}

#[async_trait]
impl ObjectStore for S3ObjectStore {
    async fn put(&self, key: &str, object: StoredObject) -> Result<(), ObjectStoreError> {
        let content_type = object
            .content_type
            .as_deref()
            .unwrap_or(DEFAULT_CONTENT_TYPE);
        self.send_upload(
            self.bucket
                .put_object_with_content_type(key, &object.bytes, content_type),
        )
        .await
        .map(|_| ())
    }

    /// Files of at least [`MULTIPART_PART_SIZE`] upload as a multipart upload
    /// whose initiation, parts and completion each get the upload timeout.
    /// The upload is aborted when any of them fails or times out, and when
    /// the caller drops the future.
    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        content_type: Option<&str>,
    ) -> Result<(), ObjectStoreError> {
        let content_type = content_type.unwrap_or(DEFAULT_CONTENT_TYPE);
        let first_part = match tokio::fs::File::open(path).await {
            Ok(mut file) => read_part(&mut file).await.map(|part| (file, part)),
            Err(_) => Err(ObjectStoreError::Operation(UPLOAD_OPERATION)),
        };
        let (mut file, first_part) = match first_part {
            Ok(opened) => opened,
            Err(error) => {
                record_operation(UPLOAD_OPERATION, "failure");
                return Err(error);
            }
        };
        if first_part.len() < MULTIPART_PART_SIZE {
            return self
                .send_upload(self.bucket.put_object_with_content_type(
                    key,
                    &first_part,
                    content_type,
                ))
                .await
                .map(|_| ());
        }
        let result = self
            .put_multipart(key, &mut file, first_part, content_type)
            .await;
        record_operation(
            UPLOAD_OPERATION,
            if result.is_ok() { "success" } else { "failure" },
        );
        result
    }

    async fn get(&self, key: &str) -> Result<StoredObject, ObjectStoreError> {
        self.get_range(key, None).await
    }

    async fn get_stream(&self, key: &str) -> Result<StoredObjectStream, ObjectStoreError> {
        self.get_range_stream(key, None).await
    }

    async fn get_range(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<StoredObject, ObjectStoreError> {
        // The response body is read before the request completes, so one
        // deadline covers both.
        let result = match self.download_bucket(range) {
            Ok(bucket) => timeout(self.download_timeout, bucket.get_object(key))
                .await
                .map_err(|_| ObjectStoreError::TimedOut(DOWNLOAD_OPERATION))
                .and_then(|result| result.map_err(classify_download_error)),
            Err(error) => Err(error),
        };
        if result.is_err() {
            record_operation(DOWNLOAD_OPERATION, "failure");
        }
        let response = result?;
        let content_type = response.headers().remove(header::CONTENT_TYPE.as_str());
        record_operation(DOWNLOAD_OPERATION, "success");
        Ok(StoredObject {
            bytes: response.into_bytes(),
            content_type,
        })
    }

    /// Streamed objects carry no content type; the catalog owns file metadata.
    async fn get_range_stream(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<StoredObjectStream, ObjectStoreError> {
        let result = match self.download_bucket(range) {
            Ok(bucket) => timeout(self.download_timeout, bucket.get_object_stream(key))
                .await
                .map_err(|_| ObjectStoreError::TimedOut(DOWNLOAD_OPERATION))
                .and_then(|result| result.map_err(classify_download_error)),
            Err(error) => Err(error),
        };
        if result.is_err() {
            record_operation(DOWNLOAD_OPERATION, "failure");
        }
        let response = result?;
        let download_timeout = self.download_timeout;
        let stream = async_stream::stream! {
            let mut body = response.bytes;
            loop {
                match timeout(download_timeout, body.try_next()).await {
                    Ok(Ok(Some(bytes))) => yield Ok(bytes),
                    Ok(Ok(None)) => {
                        record_operation(DOWNLOAD_OPERATION, "success");
                        break;
                    }
                    Ok(Err(_)) => {
                        record_operation(DOWNLOAD_OPERATION, "failure");
                        yield Err(ObjectStoreError::Operation(DOWNLOAD_OPERATION));
                        break;
                    }
                    Err(_) => {
                        record_operation(DOWNLOAD_OPERATION, "failure");
                        yield Err(ObjectStoreError::TimedOut(DOWNLOAD_OPERATION));
                        break;
                    }
                }
            }
        };
        Ok(StoredObjectStream {
            stream: Box::pin(stream),
            content_type: None,
        })
    }

    async fn delete(&self, key: &str) -> Result<(), ObjectStoreError> {
        let result = timeout(self.upload_timeout, self.bucket.delete_object(key))
            .await
            .map_err(|_| ObjectStoreError::TimedOut(DELETE_OPERATION))
            .and_then(|result| result.map_err(|_| ObjectStoreError::Operation(DELETE_OPERATION)));
        if result.is_err() {
            record_operation(DELETE_OPERATION, "failure");
        }
        result?;
        record_operation(DELETE_OPERATION, "success");
        Ok(())
    }

    async fn start_multipart(
        &self,
        key: &str,
        content_type: &str,
    ) -> Result<String, ObjectStoreError> {
        let result = self
            .upload_step(self.bucket.initiate_multipart_upload(key, content_type))
            .await
            .map(|initiated| initiated.upload_id);
        record_operation(MULTIPART_OPERATION, outcome(&result));
        result
    }

    async fn put_part(
        &self,
        key: &str,
        upload_id: &str,
        number: u32,
        bytes: Bytes,
    ) -> Result<String, ObjectStoreError> {
        let result = self
            .upload_step(self.bucket.put_multipart_chunk(
                bytes.to_vec(),
                key,
                number,
                upload_id,
                DEFAULT_CONTENT_TYPE,
            ))
            .await
            .map(|part| part.etag);
        record_operation(MULTIPART_OPERATION, outcome(&result));
        result
    }

    async fn complete_multipart(
        &self,
        key: &str,
        upload_id: &str,
        parts: &[(u32, String)],
    ) -> Result<(), ObjectStoreError> {
        let parts = parts
            .iter()
            .map(|(part_number, etag)| Part {
                part_number: *part_number,
                etag: etag.clone(),
            })
            .collect();
        let result = self
            .upload_step(self.bucket.complete_multipart_upload(key, upload_id, parts))
            .await
            .map(|_| ());
        record_operation(MULTIPART_OPERATION, outcome(&result));
        result
    }

    async fn abort_multipart(&self, key: &str, upload_id: &str) -> Result<(), ObjectStoreError> {
        let result = self
            .upload_step(self.bucket.abort_upload(key, upload_id))
            .await;
        record_operation(MULTIPART_OPERATION, outcome(&result));
        result
    }

    /// Lists at most one key. `rust-s3` has no HEAD bucket call; listing
    /// needs the same `s3:ListBucket` permission.
    async fn readiness(&self) -> Result<(), ObjectStoreError> {
        let result = timeout(
            self.download_timeout,
            self.bucket
                .list_page(String::new(), None, None, None, Some(1)),
        )
        .await
        .map_err(|_| ObjectStoreError::TimedOut(READINESS_OPERATION))
        .and_then(|listed| {
            listed.map_err(|error| match error {
                S3Error::Reqwest(error) if is_certificate_error(&error) => {
                    ObjectStoreError::UntrustedCertificate
                }
                _ => ObjectStoreError::Operation(READINESS_OPERATION),
            })
        });
        record_readiness(result.is_ok());
        result.map(|_| ())
    }
}

fn outcome<T>(result: &Result<T, ObjectStoreError>) -> &'static str {
    if result.is_ok() { "success" } else { "failure" }
}

fn record_operation(operation: &'static str, outcome: &'static str) {
    metrics::counter!("attricat_object_store_operations_total", "operation" => operation, "outcome" => outcome)
        .increment(1);
}

fn record_readiness(ready: bool) {
    record_operation(
        READINESS_OPERATION,
        if ready { "success" } else { "failure" },
    );
    metrics::gauge!("attricat_object_store_ready").set(if ready { 1.0 } else { 0.0 });
}

/// Deterministic in-memory storage for tests. It is intentionally not enabled
/// by configuration: production startup always validates the configured bucket.
pub struct FakeObjectStore {
    objects: Mutex<BTreeMap<String, StoredObject>>,
    uploads: Mutex<BTreeMap<String, FakeUpload>>,
    available: AtomicBool,
    /// Parts still accepted before uploads fail; negative accepts all.
    parts_until_failure: AtomicI64,
    largest_part: AtomicUsize,
    /// Numbers each started upload, so no two share an id.
    next_upload: AtomicU64,
}

/// An unfinished multipart upload of the fake store.
struct FakeUpload {
    key: String,
    content_type: String,
    parts: BTreeMap<u32, Bytes>,
}

/// The entity tag the fake store gives a part: its length and a digest of
/// its bytes, so a replaced part has another tag.
fn fake_part_tag(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    format!("{}-{:016x}", bytes.len(), hasher.finish())
}

impl Default for FakeObjectStore {
    /// An unavailable store, until [`FakeObjectStore::set_available`].
    fn default() -> Self {
        let store = Self::available();
        store.set_available(false);
        store
    }
}

impl FakeObjectStore {
    pub fn available() -> Self {
        Self {
            objects: Mutex::new(BTreeMap::new()),
            uploads: Mutex::new(BTreeMap::new()),
            available: AtomicBool::new(true),
            parts_until_failure: AtomicI64::new(-1),
            largest_part: AtomicUsize::new(0),
            next_upload: AtomicU64::new(1),
        }
    }

    /// Accepts `parts` more uploaded parts, then fails each until called
    /// again; `None` accepts all. Tests use it to stop a writer mid-upload.
    pub fn fail_parts_after(&self, parts: Option<u32>) {
        self.parts_until_failure
            .store(parts.map_or(-1, i64::from), Ordering::Relaxed);
    }

    /// The largest part uploaded so far, in bytes.
    pub fn largest_part(&self) -> usize {
        self.largest_part.load(Ordering::Relaxed)
    }

    pub fn set_available(&self, available: bool) {
        self.available.store(available, Ordering::Relaxed);
    }

    pub async fn object_count(&self) -> usize {
        self.objects.lock().await.len()
    }

    /// Multipart uploads started and neither completed nor aborted.
    pub async fn unfinished_upload_count(&self) -> usize {
        self.uploads.lock().await.len()
    }

    /// Keys of every stored object.
    pub async fn keys(&self) -> Vec<String> {
        self.objects.lock().await.keys().cloned().collect()
    }

    fn ensure_available(&self) -> Result<(), ObjectStoreError> {
        self.available
            .load(Ordering::Relaxed)
            .then_some(())
            .ok_or(ObjectStoreError::Unavailable)
    }
}

#[async_trait]
impl ObjectStore for FakeObjectStore {
    async fn put(&self, key: &str, object: StoredObject) -> Result<(), ObjectStoreError> {
        if let Err(error) = self.ensure_available() {
            record_operation(UPLOAD_OPERATION, "failure");
            return Err(error);
        }
        self.objects.lock().await.insert(key.to_owned(), object);
        record_operation(UPLOAD_OPERATION, "success");
        Ok(())
    }

    async fn put_file(
        &self,
        key: &str,
        path: &Path,
        content_type: Option<&str>,
    ) -> Result<(), ObjectStoreError> {
        let bytes = tokio::fs::read(path)
            .await
            .map_err(|_| ObjectStoreError::Operation(UPLOAD_OPERATION))?;
        self.put(
            key,
            StoredObject {
                bytes: Bytes::from(bytes),
                content_type: content_type.map(str::to_owned),
            },
        )
        .await
    }

    async fn get(&self, key: &str) -> Result<StoredObject, ObjectStoreError> {
        if let Err(error) = self.ensure_available() {
            record_operation(DOWNLOAD_OPERATION, "failure");
            return Err(error);
        }
        let result = self
            .objects
            .lock()
            .await
            .get(key)
            .cloned()
            .ok_or(ObjectStoreError::NotFound);
        if result.is_err() {
            record_operation(DOWNLOAD_OPERATION, "failure");
        } else {
            record_operation(DOWNLOAD_OPERATION, "success");
        }
        result
    }

    async fn get_range(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<StoredObject, ObjectStoreError> {
        let object = self.get(key).await?;
        let Some(range) = range else {
            return Ok(object);
        };
        let Some(range) = range.strip_prefix("bytes=") else {
            return Err(ObjectStoreError::Operation(DOWNLOAD_OPERATION));
        };
        let Some((start, end)) = range.split_once('-') else {
            return Err(ObjectStoreError::Operation(DOWNLOAD_OPERATION));
        };
        let start = start
            .parse::<usize>()
            .map_err(|_| ObjectStoreError::Operation(DOWNLOAD_OPERATION))?;
        let end = if end.is_empty() {
            object.bytes.len().saturating_sub(1)
        } else {
            end.parse::<usize>()
                .map_err(|_| ObjectStoreError::Operation(DOWNLOAD_OPERATION))?
                .min(object.bytes.len().saturating_sub(1))
        };
        if start > end {
            return Err(ObjectStoreError::Operation(DOWNLOAD_OPERATION));
        }
        Ok(StoredObject {
            bytes: object.bytes.slice(start..=end),
            content_type: object.content_type,
        })
    }

    async fn get_stream(&self, key: &str) -> Result<StoredObjectStream, ObjectStoreError> {
        self.get_range_stream(key, None).await
    }

    async fn get_range_stream(
        &self,
        key: &str,
        range: Option<&str>,
    ) -> Result<StoredObjectStream, ObjectStoreError> {
        let object = self.get_range(key, range).await?;
        Ok(StoredObjectStream {
            stream: Box::pin(futures_util::stream::once(async move { Ok(object.bytes) })),
            content_type: object.content_type,
        })
    }

    async fn delete(&self, key: &str) -> Result<(), ObjectStoreError> {
        if let Err(error) = self.ensure_available() {
            record_operation(DELETE_OPERATION, "failure");
            return Err(error);
        }
        self.objects.lock().await.remove(key);
        record_operation(DELETE_OPERATION, "success");
        Ok(())
    }

    async fn start_multipart(
        &self,
        key: &str,
        content_type: &str,
    ) -> Result<String, ObjectStoreError> {
        self.ensure_available()?;
        let number = self.next_upload.fetch_add(1, Ordering::Relaxed);
        let upload_id = format!("upload-{number}-{}", fake_part_tag(key.as_bytes()));
        self.uploads.lock().await.insert(
            upload_id.clone(),
            FakeUpload {
                key: key.to_owned(),
                content_type: content_type.to_owned(),
                parts: BTreeMap::new(),
            },
        );
        Ok(upload_id)
    }

    async fn put_part(
        &self,
        key: &str,
        upload_id: &str,
        number: u32,
        bytes: Bytes,
    ) -> Result<String, ObjectStoreError> {
        self.ensure_available()?;
        let left = self.parts_until_failure.load(Ordering::Relaxed);
        if left == 0 {
            return Err(ObjectStoreError::Operation(MULTIPART_OPERATION));
        }
        if left > 0 {
            self.parts_until_failure.store(left - 1, Ordering::Relaxed);
        }
        let mut uploads = self.uploads.lock().await;
        let upload = uploads
            .get_mut(upload_id)
            .filter(|upload| upload.key == key)
            .ok_or(ObjectStoreError::Operation(MULTIPART_OPERATION))?;
        self.largest_part.fetch_max(bytes.len(), Ordering::Relaxed);
        let tag = fake_part_tag(&bytes);
        upload.parts.insert(number, bytes);
        Ok(tag)
    }

    /// Checks what S3 checks: the parts ascend, each tag matches the stored
    /// part, and every part but the last has the minimum size.
    async fn complete_multipart(
        &self,
        key: &str,
        upload_id: &str,
        parts: &[(u32, String)],
    ) -> Result<(), ObjectStoreError> {
        self.ensure_available()?;
        let mut uploads = self.uploads.lock().await;
        let upload = uploads
            .get(upload_id)
            .filter(|upload| upload.key == key && !parts.is_empty())
            .ok_or(ObjectStoreError::Operation(MULTIPART_OPERATION))?;
        let mut joined = Vec::new();
        let mut previous = 0;
        for (index, (number, tag)) in parts.iter().enumerate() {
            let bytes = upload
                .parts
                .get(number)
                .filter(|bytes| *number > previous && fake_part_tag(bytes) == *tag)
                .ok_or(ObjectStoreError::Operation(MULTIPART_OPERATION))?;
            if index + 1 < parts.len() && bytes.len() < MIN_MULTIPART_PART_BYTES {
                return Err(ObjectStoreError::Operation(MULTIPART_OPERATION));
            }
            previous = *number;
            joined.extend_from_slice(bytes);
        }
        let content_type = upload.content_type.clone();
        uploads.remove(upload_id);
        drop(uploads);
        self.objects.lock().await.insert(
            key.to_owned(),
            StoredObject {
                bytes: Bytes::from(joined),
                content_type: Some(content_type),
            },
        );
        Ok(())
    }

    async fn abort_multipart(&self, key: &str, upload_id: &str) -> Result<(), ObjectStoreError> {
        self.ensure_available()?;
        let mut uploads = self.uploads.lock().await;
        if uploads
            .get(upload_id)
            .is_some_and(|upload| upload.key == key)
        {
            uploads.remove(upload_id);
        }
        Ok(())
    }

    async fn readiness(&self) -> Result<(), ObjectStoreError> {
        let result = self.ensure_available();
        record_readiness(result.is_ok());
        result
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn outages_are_told_apart_from_refusals_and_missing_objects() {
        let status = |code| S3Error::HttpFailWithBody(code, String::new());
        assert!(matches!(
            classify_download_error(status(HTTP_NOT_FOUND)),
            ObjectStoreError::NotFound
        ));
        assert!(matches!(
            classify_download_error(status(503)),
            ObjectStoreError::Unavailable
        ));
        assert!(matches!(
            classify_error(status(403), UPLOAD_OPERATION),
            ObjectStoreError::Operation(UPLOAD_OPERATION)
        ));
    }

    use super::*;

    fn values(name: &str) -> Option<String> {
        [
            ("S3_ENDPOINT", "http://127.0.0.1:9000"),
            ("S3_REGION", "us-east-1"),
            ("S3_BUCKET", "attricat-files"),
            ("S3_ACCESS_KEY_ID", "attricat-dev"),
            ("S3_FORCE_PATH_STYLE", "true"),
            ("S3_UPLOAD_TIMEOUT_SECONDS", "30"),
            ("S3_DOWNLOAD_TIMEOUT_SECONDS", "30"),
        ]
        .into_iter()
        .find_map(|(key, value)| (key == name).then(|| value.to_owned()))
    }

    fn secret() -> SecretString {
        SecretString::from("attricat-dev-secret")
    }

    /// An S3 endpoint that starts multipart uploads, never answers a part
    /// upload, and reports each abort request's query string.
    async fn stalling_multipart_endpoint() -> (String, tokio::sync::mpsc::UnboundedReceiver<String>)
    {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let (aborts, received) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let aborts = aborts.clone();
                tokio::spawn(async move {
                    let mut stream = BufReader::new(stream);
                    loop {
                        let mut request_line = String::new();
                        if stream.read_line(&mut request_line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let mut content_length = 0;
                        loop {
                            let mut line = String::new();
                            stream.read_line(&mut line).await.unwrap();
                            if line == "\r\n" {
                                break;
                            }
                            if let Some((name, value)) = line.split_once(':')
                                && name.eq_ignore_ascii_case("content-length")
                            {
                                content_length = value.trim().parse().unwrap();
                            }
                        }
                        let mut words = request_line.split_whitespace();
                        let (method, target) = (words.next().unwrap(), words.next().unwrap());
                        let body = match method {
                            "PUT" => std::future::pending().await,
                            "POST" => {
                                "<InitiateMultipartUploadResult><Bucket>attricat-files</Bucket>\
                                 <Key>key</Key><UploadId>upload-1</UploadId>\
                                 </InitiateMultipartUploadResult>"
                            }
                            _ => {
                                aborts
                                    .send(target.split_once('?').unwrap().1.to_owned())
                                    .unwrap();
                                ""
                            }
                        };
                        let mut discarded = vec![0; content_length];
                        stream.read_exact(&mut discarded).await.unwrap();
                        let status = if body.is_empty() {
                            "204 No Content"
                        } else {
                            "200 OK"
                        };
                        let response = format!(
                            "HTTP/1.1 {status}\r\ncontent-length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        stream.write_all(response.as_bytes()).await.unwrap();
                    }
                });
            }
        });
        (endpoint, received)
    }

    #[tokio::test]
    async fn timed_out_or_dropped_multipart_uploads_are_aborted() {
        let (endpoint, mut aborts) = stalling_multipart_endpoint().await;
        let mut store = S3ObjectStore::new(
            StorageConfig::from_values(
                |name| {
                    if name == "S3_ENDPOINT" {
                        Some(endpoint.clone())
                    } else {
                        values(name)
                    }
                },
                Some(secret()),
            )
            .unwrap(),
        )
        .unwrap();
        store.upload_timeout = Duration::from_millis(200);
        let path =
            std::env::temp_dir().join(format!("attricat-storage-multipart-{}", std::process::id()));
        tokio::fs::write(&path, vec![0; MULTIPART_PART_SIZE + 1])
            .await
            .unwrap();

        assert!(matches!(
            store.put_file("key", &path, None).await,
            Err(ObjectStoreError::TimedOut(UPLOAD_OPERATION))
        ));
        assert_eq!(
            timeout(Duration::from_secs(5), aborts.recv())
                .await
                .expect("the upload is aborted"),
            Some("uploadId=upload-1".to_owned())
        );

        // A caller that gives up first still leaves no upload behind.
        store.upload_timeout = Duration::from_secs(30);
        assert!(
            timeout(
                Duration::from_millis(200),
                store.put_file("key", &path, None)
            )
            .await
            .is_err()
        );
        assert_eq!(
            timeout(Duration::from_secs(5), aborts.recv())
                .await
                .expect("the upload is aborted"),
            Some("uploadId=upload-1".to_owned())
        );
        tokio::fs::remove_file(&path).await.unwrap();
    }

    #[test]
    fn storage_config_requires_each_setting() {
        let error = StorageConfig::from_values(
            |name| (name != "S3_BUCKET").then(|| values(name)).flatten(),
            Some(secret()),
        );
        assert!(matches!(
            error,
            Err(StorageConfigError::Missing("S3_BUCKET"))
        ));
        let error = StorageConfig::from_values(values, None);
        assert!(matches!(
            error,
            Err(StorageConfigError::MissingSecret("s3_secret_access_key"))
        ));
    }

    #[test]
    fn path_style_and_timeouts_have_defaults() {
        let config = StorageConfig::from_values(
            |name| match name {
                "S3_FORCE_PATH_STYLE" | "S3_UPLOAD_TIMEOUT_SECONDS" => None,
                "S3_DOWNLOAD_TIMEOUT_SECONDS" => Some(String::new()),
                _ => values(name),
            },
            Some(secret()),
        )
        .unwrap();
        assert!(!config.force_path_style);
        assert_eq!(config.upload_timeout, Duration::from_secs(30));
        assert_eq!(config.download_timeout, Duration::from_secs(30));
    }

    #[test]
    fn storage_config_rejects_invalid_path_style_and_timeouts() {
        let error = StorageConfig::from_values(
            |name| {
                if name == "S3_FORCE_PATH_STYLE" {
                    Some("yes".to_owned())
                } else {
                    values(name)
                }
            },
            Some(secret()),
        );
        assert!(matches!(
            error,
            Err(StorageConfigError::InvalidBoolean("S3_FORCE_PATH_STYLE"))
        ));

        let error = StorageConfig::from_values(
            |name| {
                if name == "S3_UPLOAD_TIMEOUT_SECONDS" {
                    Some("0".to_owned())
                } else {
                    values(name)
                }
            },
            Some(secret()),
        );
        assert!(matches!(
            error,
            Err(StorageConfigError::InvalidTimeout(
                "S3_UPLOAD_TIMEOUT_SECONDS"
            ))
        ));
    }

    #[test]
    fn download_errors_classify_missing_keys_and_other_failures() {
        let missing = S3Error::HttpFailWithBody(HTTP_NOT_FOUND, "<Code>NoSuchKey</Code>".into());
        assert!(matches!(
            classify_download_error(missing),
            ObjectStoreError::NotFound
        ));

        let provider_failure = S3Error::HttpFailWithBody(500, "<Code>InternalError</Code>".into());
        assert!(matches!(
            classify_download_error(provider_failure),
            ObjectStoreError::Unavailable
        ));

        assert!(matches!(
            classify_download_error(S3Error::HttpFail),
            ObjectStoreError::Operation(DOWNLOAD_OPERATION)
        ));
    }

    #[test]
    fn ranged_downloads_carry_the_range_header_and_others_do_not() {
        let store = S3ObjectStore::new(
            StorageConfig::from_values(values, Some(secret())).expect("valid test config"),
        )
        .expect("bucket handle");
        assert!(
            store
                .download_bucket(None)
                .unwrap()
                .extra_headers
                .get(header::RANGE)
                .is_none()
        );
        let ranged = store.download_bucket(Some("bytes=0-6")).unwrap();
        assert_eq!(
            ranged.extra_headers.get(header::RANGE).unwrap(),
            "bytes=0-6"
        );
        assert!(matches!(
            store.download_bucket(Some("bytes=0-\n6")),
            Err(ObjectStoreError::Operation(DOWNLOAD_OPERATION))
        ));
    }

    #[tokio::test]
    async fn fake_multipart_uploads_join_parts_and_check_what_s3_checks() {
        let store = FakeObjectStore::available();
        let upload = store
            .start_multipart("archive", "application/zip")
            .await
            .unwrap();
        let first = Bytes::from(vec![1; MIN_MULTIPART_PART_BYTES]);
        let first_tag = store
            .put_part("archive", &upload, 1, first.clone())
            .await
            .unwrap();
        let last_tag = store
            .put_part("archive", &upload, 2, Bytes::from_static(b"end"))
            .await
            .unwrap();
        // A stale tag, as when another worker replaced the part, is refused.
        assert!(
            store
                .complete_multipart(
                    "archive",
                    &upload,
                    &[(1, "stale".into()), (2, last_tag.clone())]
                )
                .await
                .is_err()
        );
        store
            .complete_multipart("archive", &upload, &[(1, first_tag), (2, last_tag)])
            .await
            .unwrap();
        let object = store.get("archive").await.unwrap();
        assert_eq!(object.bytes.len(), MIN_MULTIPART_PART_BYTES + 3);
        assert!(object.bytes.ends_with(b"end"));
        assert_eq!(store.unfinished_upload_count().await, 0);

        let small = store.start_multipart("other", "text/plain").await.unwrap();
        let tag = store
            .put_part("other", &small, 1, Bytes::from_static(b"tiny"))
            .await
            .unwrap();
        let end = store
            .put_part("other", &small, 2, Bytes::from_static(b"end"))
            .await
            .unwrap();
        assert!(
            store
                .complete_multipart("other", &small, &[(1, tag), (2, end)])
                .await
                .is_err(),
            "a part before the last is below the minimum size"
        );
        store.abort_multipart("other", &small).await.unwrap();
        assert_eq!(store.unfinished_upload_count().await, 0);
    }

    #[tokio::test]
    async fn fake_store_round_trips_and_reports_unavailability() {
        let store = FakeObjectStore::available();
        store.readiness().await.unwrap();
        let object = StoredObject {
            bytes: Bytes::from_static(b"file contents"),
            content_type: Some("text/plain".to_owned()),
        };
        store.put("opaque-key", object.clone()).await.unwrap();
        assert_eq!(store.get("opaque-key").await.unwrap(), object);
        let streamed = store
            .get_range_stream("opaque-key", Some("bytes=0-3"))
            .await
            .unwrap();
        let bytes = streamed
            .stream
            .try_fold(Vec::new(), |mut collected, chunk| async move {
                collected.extend_from_slice(&chunk);
                Ok(collected)
            })
            .await
            .unwrap();
        assert_eq!(bytes, b"file");
        store.delete("opaque-key").await.unwrap();
        assert!(store.get("opaque-key").await.is_err());
        store.set_available(false);
        assert!(matches!(
            store.readiness().await,
            Err(ObjectStoreError::Unavailable)
        ));
    }
}
