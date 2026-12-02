//! Host functions extensions call, and the request parsing they share.

use super::*;

/// The export lease holder of an operation run.
pub(super) fn run_lease_holder(run_id: Uuid) -> String {
    format!("run:{run_id}")
}

/// The export lease holder of one handler's delivery of an event.
pub(super) fn handler_lease_holder(event_id: Uuid, handler_id: &str) -> String {
    format!("handler:{event_id}:{handler_id}")
}

impl HostState {
    pub(super) fn new(
        installation: ExtensionRuntimeInstallation,
        repository: AttricatRepository,
        max_memory_bytes: usize,
    ) -> Self {
        Self {
            installation,
            repository,
            limits: InvocationLimits::new(max_memory_bytes, MAX_TABLE_ELEMENTS),
            log_bytes_left: MAX_INVOCATION_LOG_BYTES,
            lease_holder: None,
            run_id: None,
            run_facts: Arc::default(),
            network_wait: NetworkWait::default(),
            receiving_webhook: false,
            hook: ExtensionHook::Operation,
        }
    }

    pub(super) fn require(&self, capability: &str) -> Result<(), ExtensionRuntimeError> {
        if self
            .installation
            .capability_grants
            .iter()
            .any(|grant| grant == capability)
        {
            Ok(())
        } else {
            Err(ExtensionRuntimeError::Denied(format!(
                "missing capability '{capability}'"
            )))
        }
    }
}

impl HostState {
    pub(super) async fn call(
        &mut self,
        operation: String,
        request: String,
    ) -> Result<String, String> {
        if request.len() > MAX_HOST_JSON_BYTES {
            return Err("request exceeds host JSON limit".into());
        }
        if self.receiving_webhook {
            Self::allow_during_receive(&operation)?;
        }
        let required = match operation.as_str() {
            "configuration.get.v1" => "configuration.read",
            "secrets.get.v1" => "secrets.read",
            "storage.get.v1" | "storage.set.v1" | "storage.put.v1" | "storage.delete.v1"
            | "storage.list.v1" => "storage.extension",
            "attricat.read.v1" => "attricat.read",
            // Annotation-only batches need only the separately granted
            // annotation capability; any value intent still needs attricat.write.
            "attricat.command.v1" => {
                match parse_storage_request::<AttricatCommandRequest>(&request) {
                    Ok(AttricatCommandRequest::Batch { batch })
                        if !batch.intents.is_empty()
                            && batch
                                .intents
                                .iter()
                                .all(ExtensionAttricatIntent::is_annotation) =>
                    {
                        "attricat.annotations.write"
                    }
                    _ => "attricat.write",
                }
            }
            "events.emit.v1" => "events.emit",
            "network.request.v1" | "network.request.v2" => "network.request",
            "mappings.get.v1"
            | "mappings.list.v1"
            | "mappings.begin.v1"
            | "mappings.commit.v1"
            | "mappings.release.v1"
            | "mappings.delete.v1" => "exports.mappings",
            "connections.get.v1" | "connections.list.v1" => "connections.use",
            "files.link.v1" => "attricat.files.public_links",
            "webhooks.receipt.get.v1" => crate::extensions::WEBHOOKS_RECEIVE_CAPABILITY,
            _ => return Err("unknown host operation".into()),
        };
        // The invocation was selected from a snapshot, but grants, configuration,
        // containment, lifecycle state, or the installed release can change while
        // untrusted component code is running. Refresh the entire snapshot at
        // every host call; merely checking that one still exists would retain
        // revoked grants in `self.installation`.
        self.refresh_installation().await?;
        if let Err(error) = self.require(required) {
            counter!(
                "attricat_extension_host_calls_total",
                "extension" => self.installation.extension_id.clone(),
                "hook" => self.hook.label(),
                "outcome" => "denied",
                "operation" => operation
            )
            .increment(1);
            return Err(error.to_string());
        }
        if operation == "configuration.get.v1" {
            return Ok(self.installation.configuration.to_string());
        }
        if operation == "events.emit.v1" {
            let input: EventEmit = parse_event_emit_request(&request)?;
            // The snapshot was refreshed at the start of this host call.
            self.repository
                .emit_extension_event_with(
                    &self.installation,
                    &input.contract_id,
                    &input.aggregate_kind,
                    parse_uuid(&input.aggregate_id, "event aggregate ID")?,
                    input.payload,
                )
                .await
                .map_err(|error| error.to_string())?;
            return Ok("null".to_owned());
        }
        if operation == "attricat.read.v1" {
            return self.attricat_read_call(&request).await;
        }
        if operation == "attricat.command.v1" {
            return self.attricat_command_call(&request).await;
        }
        if operation == "secrets.get.v1" {
            let input: SecretGet = parse_host_request(&request, "secret request")?;
            valid_secret_name(&input.name)?;
            let value = self
                .repository
                .extension_secret_value(&self.installation.extension_id, &input.name)
                .await
                .map_err(|_| "secret lookup failed")?
                .ok_or_else(|| "secret reference is unavailable".to_owned())?;
            // A secret is returned only to the invoking component; it is never
            // logged, traced, persisted, or included in a management response.
            return Ok(json!({"value": value}).to_string());
        }
        if operation == "network.request.v1" {
            let network_wait = self.network_wait.clone();
            return network_wait.around(self.network_request(&request)).await;
        }
        if operation == "network.request.v2" {
            let network_wait = self.network_wait.clone();
            return network_wait.around(self.network_request_v2(&request)).await;
        }
        if operation.starts_with("mappings.") {
            return self.mappings_call(&operation, &request).await;
        }
        if operation.starts_with("connections.") {
            return self.connections_call(&operation, &request).await;
        }
        if operation == "files.link.v1" {
            return self.file_link_call(&request).await;
        }
        if operation == "webhooks.receipt.get.v1" {
            return self.webhook_receipt_call(&request).await;
        }
        self.storage_call(&operation, &request).await
    }

    pub(super) async fn log(&mut self, level: String, message: String) -> Result<(), String> {
        self.require_active("logging.write").await?;
        if message.len() > MAX_HOST_MESSAGE_BYTES
            || !matches!(
                level.as_str(),
                "trace" | "debug" | "info" | "warn" | "error"
            )
        {
            return Err("invalid bounded log entry".into());
        }
        // Past its budget a component loses its logs, not its work.
        let Some(left) = self.log_bytes_left.checked_sub(message.len()) else {
            return Ok(());
        };
        self.log_bytes_left = left;
        tracing::info!(extension = %self.installation.extension_id, %level, message = %message, "extension host log");
        Ok(())
    }
}

impl HostState {
    pub(super) async fn read(
        &mut self,
        request: wit::api::ReadRequest,
    ) -> Result<wit::api::ReadResponse, String> {
        self.require_active("attricat.read").await?;
        let (record_id, context_id) = match request {
            wit::api::ReadRequest::Record(input) | wit::api::ReadRequest::Values(input) => {
                (parse_uuid(&input.record_id, "record ID")?, None)
            }
            wit::api::ReadRequest::Resolved(input) => (
                parse_uuid(&input.record_id, "record ID")?,
                Some(parse_uuid(&input.context_id, "context ID")?),
            ),
        };
        let read = self.record_read(record_id, context_id).await?;
        Ok(wit::api::ReadResponse {
            record: bounded_serialize(&read.record)?,
            blueprint: bounded_serialize(&read.blueprint)?,
            direct_values: bounded_serialize(&read.direct_values)?,
            resolved_values: read
                .resolved_values
                .as_ref()
                .map(bounded_serialize)
                .transpose()?,
        })
    }

    /// One record with its pinned blueprint revision and direct values, and
    /// with a context its values resolved through the fallback chain. Both
    /// the typed `api.read` and the `record` read operation answer with it.
    pub(super) async fn record_read(
        &self,
        record_id: Uuid,
        context_id: Option<Uuid>,
    ) -> Result<RecordRead, String> {
        let record = self
            .repository
            .get_record_with_revision(record_id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "record not found".to_owned())?;
        let blueprint = self
            .repository
            .get_blueprint_revision(record.blueprint_id, record.blueprint_version)
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "blueprint revision not found".to_owned())?;
        let direct_values = self
            .repository
            .current_values(record_id)
            .await
            .map_err(|error| error.to_string())?;
        let resolved_values = match context_id {
            Some(context_id) => Some(
                self.repository
                    .resolved_preview(record_id, context_id, 0)
                    .await
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| "record not found".to_owned())?,
            ),
            None => None,
        };
        Ok(RecordRead {
            record,
            blueprint,
            direct_values,
            resolved_values,
        })
    }

    pub(super) async fn write(
        &mut self,
        request: wit::api::WriteRequest,
    ) -> Result<wit::api::WriteResponse, String> {
        self.require_active("attricat.write").await?;
        if request.values.is_empty() || request.values.len() > MAX_WRITE_VALUES {
            return Err(format!("writes require 1-{MAX_WRITE_VALUES} scalar values"));
        }
        let record_id = parse_uuid(&request.record_id, "record ID")?;
        let values = request
            .values
            .into_iter()
            .map(|value| {
                let attribute_id = value
                    .attribute_id
                    .as_deref()
                    .map(|id| parse_uuid(id, "attribute ID"))
                    .transpose()?;
                if (attribute_id.is_some()) == (value.attribute_code.is_some()) {
                    return Err("each write requires exactly one attribute selector".into());
                }
                Ok(NewAttributeValue::Scalar {
                    attribute_id,
                    attribute_code: value.attribute_code,
                    context_id: Some(parse_uuid(&value.context_id, "context ID")?),
                    value: parse_bounded_json(&value.value, "attribute value")?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let repository = self
            .repository
            .for_extension(&self.installation.extension_id);
        let values = AttricatMutationService::new(&repository)
            .append_values(
                record_id,
                AppendAttributeValues {
                    values,
                    expected_updated_at: None,
                },
            )
            .await
            .map_err(|error| error.to_string())?;
        Ok(wit::api::WriteResponse {
            values: bounded_serialize(&values)?,
        })
    }

    pub(super) async fn scoped_configuration_get(
        &mut self,
        scope: wit::api::ConfigurationScope,
    ) -> Result<Option<String>, String> {
        self.require_active("configuration.write").await?;
        let value = self
            .repository
            .extension_scoped_configuration_get(
                &self.installation.extension_id,
                self.installation.installed_release_id,
                &to_configuration_scope(scope)?,
            )
            .await
            .map_err(|error| error.to_string())?;
        value.as_ref().map(bounded_serialize).transpose()
    }

    pub(super) async fn scoped_configuration_set(
        &mut self,
        request: wit::api::ScopedConfigurationUpdate,
    ) -> Result<(), String> {
        self.require_active("configuration.write").await?;
        let value = parse_bounded_json(&request.value, "scoped configuration value")?;
        self.repository
            .extension_scoped_configuration_set(
                &self.installation.extension_id,
                self.installation.installed_release_id,
                &to_configuration_scope(request.scope)?,
                value,
            )
            .await
            .map_err(|error| error.to_string())
    }
}

impl HostState {
    /// Replaces the installation snapshot with the current authorized one.
    pub(super) async fn refresh_installation(&mut self) -> Result<(), String> {
        let installation = self
            .repository
            .runtime_extension_installation(
                &self.installation.extension_id,
                self.installation.installed_release_id,
            )
            .await
            .map_err(|_| "extension authorization could not be checked")?
            .ok_or_else(|| "extension invocation is no longer authorized".to_owned())?;
        self.installation = installation;
        Ok(())
    }

    /// [`Self::require_active`] for several capabilities with one refresh.
    pub(super) async fn require_all_active<'a>(
        &mut self,
        capabilities: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), String> {
        let capabilities: Vec<&str> = capabilities.into_iter().collect();
        if capabilities.is_empty() {
            return Ok(());
        }
        self.refresh_installation().await?;
        for capability in capabilities {
            self.require(capability)
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    pub(super) async fn require_active(&mut self, capability: &str) -> Result<(), String> {
        self.refresh_installation().await?;
        self.require(capability).map_err(|error| error.to_string())
    }

    /// The v1 JSON host call is retained for older components. Unlike generic
    /// search it exposes only the two bounded extension-data operations below.
    pub(super) async fn attricat_read_call(&self, request: &str) -> Result<String, String> {
        let input: AttricatReadRequest = parse_storage_request(request)?;
        match input {
            AttricatReadRequest::Page {
                blueprint_id,
                blueprint_version,
                context_id,
                publication_context_id,
                cursor,
                limit,
            } => {
                let page = self
                    .repository
                    .extension_attricat_page(ExtensionAttricatPageRequest {
                        blueprint_id: parse_uuid(&blueprint_id, "blueprint ID")?,
                        blueprint_version,
                        context_id: context_id
                            .as_deref()
                            .map(|value| parse_uuid(value, "context ID"))
                            .transpose()?,
                        publication_context_id: publication_context_id
                            .as_deref()
                            .map(|value| parse_uuid(value, "publication context ID"))
                            .transpose()?,
                        cursor,
                        limit,
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                bounded_serialize(&page)
            }
            AttricatReadRequest::Changes {
                blueprint_id,
                blueprint_version,
                cursor,
                limit,
            } => {
                let page = self
                    .repository
                    .extension_attricat_changes(
                        parse_uuid(&blueprint_id, "blueprint ID")?,
                        blueprint_version,
                        cursor,
                        limit,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                bounded_serialize(&page)
            }
            AttricatReadRequest::Lookup {
                blueprint_id,
                blueprint_version,
                attribute_id,
                value,
            } => {
                let record = self
                    .repository
                    .extension_attricat_lookup(
                        parse_uuid(&blueprint_id, "blueprint ID")?,
                        blueprint_version,
                        parse_uuid(&attribute_id, "attribute ID")?,
                        &value,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                bounded_serialize(&record)
            }
            AttricatReadRequest::Record {
                record_id,
                context_id,
            } => {
                let context_id = context_id
                    .as_deref()
                    .map(|value| parse_uuid(value, "context ID"))
                    .transpose()?;
                let read = self
                    .record_read(parse_uuid(&record_id, "record ID")?, context_id)
                    .await?;
                bounded_serialize(&read)
            }
            AttricatReadRequest::Blueprint { code } => {
                let blueprint = self
                    .repository
                    .get_blueprint_by_code(&code)
                    .await
                    .map_err(|error| error.to_string())?;
                bounded_serialize(&blueprint)
            }
            AttricatReadRequest::Context { code } => {
                let context = self
                    .repository
                    .get_context_by_code(&code)
                    .await
                    .map_err(|error| error.to_string())?;
                bounded_serialize(&context)
            }
            AttricatReadRequest::Movements {
                record_id,
                after,
                limit,
            } => {
                let record_id = parse_uuid(&record_id, "record ID")?;
                let page = self
                    .repository
                    .movement_ledger(record_id, after.unwrap_or(0), i64::from(limit))
                    .await
                    .map_err(|error| error.to_string())?;
                bounded_serialize(&page)
            }
            AttricatReadRequest::Incoming {
                record_id,
                relationships,
                cursor,
                limit,
            } => {
                if relationships.is_empty() {
                    return Err("incoming relationships must name at least one field".into());
                }
                if limit == 0 || limit > MAX_EXTENSION_ATTRICAT_PAGE_SIZE {
                    return Err(format!(
                        "incoming relationship limit must be 1-{MAX_EXTENSION_ATTRICAT_PAGE_SIZE}"
                    ));
                }
                let cursor = cursor
                    .as_deref()
                    .map(|cursor| {
                        decode_search_cursor(cursor)
                            .ok_or_else(|| "incoming relationship cursor is invalid".to_owned())
                    })
                    .transpose()?;
                let page = self
                    .repository
                    .incoming_relationships(
                        parse_uuid(&record_id, "record ID")?,
                        relationships,
                        i64::from(limit),
                        cursor,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                bounded_serialize(&page)
            }
        }
    }

    pub(super) async fn attricat_command_call(&self, request: &str) -> Result<String, String> {
        let input: AttricatCommandRequest = parse_storage_request(request)?;
        let AttricatCommandRequest::Batch { batch } = input;
        for capability in batch_capabilities(&batch) {
            self.require(capability)
                .map_err(|error| error.to_string())?;
        }
        let repository = self
            .repository
            .for_extension(&self.installation.extension_id);
        let outcomes = AttricatMutationService::new(&repository)
            .execute_extension_attricat_batch(batch)
            .await
            .map_err(|error| error.to_string())?;
        bounded_serialize(&outcomes)
    }

    /// Executes a single brokered HTTPS request. There are intentionally no
    /// redirects or ambient sockets: DNS is resolved and checked before the
    /// rustls client is pinned to those public addresses.
    pub(super) async fn network_request(&self, request: &str) -> Result<String, String> {
        let input: NetworkRequest = parse_host_request(request, "network request")?;
        let method =
            Method::from_bytes(input.method.as_bytes()).map_err(|_| "invalid HTTP method")?;
        let url = Url::parse(&input.url).map_err(|_| "invalid HTTPS URL")?;
        if url.scheme() != "https"
            || url.query().is_some()
            || url.fragment().is_some()
            || url.username() != ""
            || url.password().is_some()
        {
            return Err("only query-free HTTPS destinations are allowed".into());
        }
        let rule = self
            .installation
            .manifest
            .host_permissions
            .iter()
            .chain(self.installation.manifest.optional_host_permissions.iter())
            .find(|rule| {
                rule.id == input.host_permission_id
                    && self.installation.host_permission_grants.contains(&rule.id)
                    && rule.allows_request(&url, method.as_str())
            })
            .ok_or_else(|| "destination is not granted by a host permission".to_owned())?;
        let body = input.body.unwrap_or_default();
        if body.len() as u64 > rule.max_request_bytes {
            return Err("request body exceeds host permission limit".into());
        }
        let host = url
            .host_str()
            .ok_or_else(|| "HTTPS URL needs a host".to_owned())?;
        let port = url
            .port_or_known_default()
            .ok_or_else(|| "HTTPS URL needs a port".to_owned())?;
        // Admit the call before DNS so failed and slow lookups also consume the
        // extension's network budget. A reqwest timeout does not cover this lookup.
        if network_v2::admit_request(&self.repository, &self.installation, rule)
            .await
            .is_err()
        {
            return Err("network request rate limit exceeded".into());
        }
        let timeout = Duration::from_millis(rule.timeout_ms);
        let addresses = resolve_public_destination(host, port, timeout).await?;
        let mut headers = reqwest::header::HeaderMap::new();
        for (name, value) in input.headers.unwrap_or_default() {
            let header_name = reqwest::header::HeaderName::from_bytes(name.as_bytes())
                .map_err(|_| "invalid request header")?;
            if RESERVED_REQUEST_HEADERS.contains(&header_name.as_str())
                || value.len() > MAX_REQUEST_HEADER_VALUE_BYTES
            {
                return Err("unsafe request header".into());
            }
            headers.insert(
                header_name,
                reqwest::header::HeaderValue::from_str(&value)
                    .map_err(|_| "invalid request header")?,
            );
        }
        if let Some(key) = &input.idempotency_key {
            if key.is_empty()
                || key.len() > MAX_IDEMPOTENCY_KEY_BYTES
                || headers.contains_key("idempotency-key")
            {
                return Err("invalid idempotency key".into());
            }
            headers.insert(
                "idempotency-key",
                reqwest::header::HeaderValue::from_str(key)
                    .map_err(|_| "invalid idempotency key")?,
            );
        }
        for item in input.secret_headers.unwrap_or_default() {
            valid_secret_name(&item.secret)?;
            let name = reqwest::header::HeaderName::from_bytes(item.header.as_bytes())
                .map_err(|_| "invalid secret header")?;
            if RESERVED_REQUEST_HEADERS.contains(&name.as_str())
                || item.prefix.len() > MAX_SECRET_HEADER_PREFIX_BYTES
            {
                return Err("unsafe secret header".into());
            }
            let secret = self
                .repository
                .extension_secret_value(&self.installation.extension_id, &item.secret)
                .await
                .map_err(|_| "secret lookup failed")?
                .ok_or_else(|| "secret reference is unavailable".to_owned())?;
            headers.insert(
                name,
                reqwest::header::HeaderValue::from_str(&(item.prefix + &secret))
                    .map_err(|_| "secret cannot be used as a header")?,
            );
        }
        let client = pinned_client(host, &addresses, timeout)?;
        let started = Instant::now();
        let response = client
            .request(method, url)
            .headers(headers)
            .body(body)
            .send()
            .await
            .map_err(|_| {
                // No automatic retries: a timeout or transport failure may have
                // reached the peer. Callers retry only with their own stable
                // idempotency key understood by the destination.
                "network request has an uncertain external outcome"
            })?;
        if response.status().is_redirection() {
            return Err("redirect responses are denied".into());
        }
        let status = response.status().as_u16();
        let response_headers = response
            .headers()
            .iter()
            .filter_map(|(name, value)| {
                matches!(name.as_str(), "content-type" | "etag" | "retry-after")
                    .then(|| {
                        value
                            .to_str()
                            .ok()
                            .map(|value| (name.to_string(), value.to_string()))
                    })
                    .flatten()
            })
            .collect::<HashMap<_, _>>();
        if response
            .content_length()
            .is_some_and(|length| length > rule.max_response_bytes)
        {
            return Err("response exceeds host permission limit".into());
        }
        let mut bytes = Vec::new();
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| "network response failed")?;
            if bytes.len().saturating_add(chunk.len()) > rule.max_response_bytes as usize {
                return Err("response exceeds host permission limit".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        metrics::histogram!("attricat_extension_network_duration_seconds", "extension" => self.installation.extension_id.clone(), "host_permission" => rule.id.clone()).record(started.elapsed());
        Ok(
            json!({"status":status,"headers":response_headers,"body_base64":BASE64.encode(bytes)})
                .to_string(),
        )
    }

    pub(super) async fn storage_call(
        &self,
        operation: &str,
        request: &str,
    ) -> Result<String, String> {
        let release_id = self.installation.installed_release_id;
        let extension_id = &self.installation.extension_id;
        match operation {
            "storage.get.v1" => {
                let input: StorageGet = parse_storage_request(request)?;
                let result = self
                    .repository
                    .extension_storage_get(extension_id, release_id, &input.key)
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(serde_json::to_string(
                    &result.map(|entry| json!({"value": entry.value, "revision": entry.revision})),
                )
                .expect("storage result serializes"))
            }
            "storage.set.v1" | "storage.put.v1" => {
                let input: StorageSet = parse_storage_request(request)?;
                let revision = self
                    .repository
                    .extension_storage_set(
                        extension_id,
                        release_id,
                        &input.key,
                        input.value,
                        input.expected_revision,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(json!({"revision": revision}).to_string())
            }
            "storage.delete.v1" => {
                let input: StorageDelete = parse_storage_request(request)?;
                self.repository
                    .extension_storage_delete(
                        extension_id,
                        release_id,
                        &input.key,
                        input.expected_revision,
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                Ok("null".to_owned())
            }
            "storage.list.v1" => {
                let input: StorageList = parse_storage_request(request)?;
                let page = self
                    .repository
                    .extension_storage_list(
                        extension_id,
                        release_id,
                        input.prefix.as_deref(),
                        input.cursor.as_deref(),
                        input.limit.unwrap_or(DEFAULT_LIST_PAGE_SIZE),
                    )
                    .await
                    .map_err(|error| error.to_string())?;
                Ok(json!({"entries": page.entries.into_iter().map(|entry| json!({"key": entry.key, "value": entry.value, "revision": entry.revision})).collect::<Vec<_>>(), "cursor": page.cursor}).to_string())
            }
            _ => Err("host operation is not enabled by this deployment".into()),
        }
    }
}

/// Capabilities required by a catalog batch: annotation intents are governed
/// by `attricat.annotations.write`, value intents by `attricat.write`.
pub(super) fn batch_capabilities(batch: &ExtensionAttricatBatch) -> Vec<&'static str> {
    let mut capabilities = Vec::new();
    if batch
        .intents
        .iter()
        .any(ExtensionAttricatIntent::is_annotation)
    {
        capabilities.push("attricat.annotations.write");
    }
    if batch.intents.iter().any(|intent| !intent.is_annotation()) {
        capabilities.push("attricat.write");
    }
    capabilities
}

pub(super) fn bounded_serialize(value: &impl serde::Serialize) -> Result<String, String> {
    let serialized =
        serde_json::to_string(value).map_err(|_| "response serialization failed".to_owned())?;
    if serialized.len() > MAX_HOST_RESPONSE_JSON_BYTES {
        Err("response exceeds host JSON limit".into())
    } else {
        Ok(serialized)
    }
}

pub(super) fn parse_bounded_json(value: &str, label: &str) -> Result<Value, String> {
    if value.len() > MAX_HOST_JSON_BYTES {
        return Err(format!("{label} exceeds host JSON limit"));
    }
    serde_json::from_str(value).map_err(|_| format!("invalid {label}"))
}

pub(super) fn parse_uuid(value: &str, label: &str) -> Result<Uuid, String> {
    if value.len() > MAX_EXTENSION_IDENTIFIER_BYTES {
        return Err(format!("invalid {label}"));
    }
    value.parse().map_err(|_| format!("invalid {label}"))
}

pub(super) fn to_configuration_scope(
    scope: wit::api::ConfigurationScope,
) -> Result<ExtensionConfigurationScope, String> {
    let kind = match scope.kind {
        wit::api::ConfigurationScopeKind::Blueprint => {
            crate::extensions::ConfigurationScope::Blueprint
        }
        wit::api::ConfigurationScopeKind::Attribute => {
            crate::extensions::ConfigurationScope::Attribute
        }
    };
    Ok(ExtensionConfigurationScope {
        kind,
        blueprint_id: parse_uuid(&scope.blueprint_id, "blueprint ID")?,
        blueprint_version: scope.blueprint_version,
        attribute_id: scope
            .attribute_id
            .as_deref()
            .map(|id| parse_uuid(id, "attribute ID"))
            .transpose()?,
    })
}

pub(super) fn parse_event_emit_request(request: &str) -> Result<EventEmit, String> {
    let input: EventEmit =
        serde_json::from_str(request).map_err(|_| "invalid event emission request".to_owned())?;
    if input.contract_id.is_empty()
        || input.contract_id.len() > MAX_EXTENSION_IDENTIFIER_BYTES
        || input.aggregate_kind.is_empty()
        || input.aggregate_kind.len() > MAX_EXTENSION_IDENTIFIER_BYTES
        || !input.payload.is_object()
    {
        return Err("invalid event emission request".into());
    }
    Ok(input)
}

pub(super) fn parse_storage_request<T: for<'de> Deserialize<'de>>(
    request: &str,
) -> Result<T, String> {
    serde_json::from_str(request).map_err(|_| "invalid storage request".to_owned())
}

pub(super) fn parse_host_request<T: for<'de> Deserialize<'de>>(
    request: &str,
    label: &str,
) -> Result<T, String> {
    if request.len() > MAX_HOST_JSON_BYTES {
        return Err(format!("{label} exceeds host JSON limit"));
    }
    serde_json::from_str(request).map_err(|_| format!("invalid {label}"))
}

pub(super) fn valid_secret_name(name: &str) -> Result<(), String> {
    if crate::repository::valid_extension_secret_name(name) {
        Ok(())
    } else {
        Err("invalid secret reference".into())
    }
}
