use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use api::{
    MIGRATOR, agent_worker, blueprint_migration_worker,
    config::{BootstrapConfig, Config},
    constants::{MAINTENANCE_POOL_CONNECTIONS, READINESS_PROBE_PERMITS},
    default_extensions, event_dispatcher, extension_policy,
    extension_registry::GitHubRegistry,
    extension_runtime::{self, ComponentCompiler, ExtensionRuntime, ExtensionRuntimeConfig},
    file_access::AllowFileAccess,
    http::{
        AppState, BuildInfo, ClientConfig, OidcSettings, OperatorToken, SampleAccount,
        SampleLogins, SolutionPackCatalog, StreamControl, router,
    },
    mail::SmtpMailDelivery,
    maintenance, migration_connect_options,
    pool_metrics::{self, DatabasePool, ServiceProcess},
    record_import_worker,
    repository::{
        AttricatRepository, RepositoryError, SAMPLE_ACCOUNT_ROLES, SystemRepository,
        WorkspaceExportLimits,
    },
    resource_metrics, rule_runtime,
    runtime::{clear_stale_temp_files, ready_object_store, shutdown_signal},
    solution_pack_extensions::{
        LocalExtensionReleases, OfficialExtensionRegistry, OfficialExtensionReleases,
    },
    solution_pack_housekeeping, solution_pack_install_worker,
    solution_pack_installs::{
        LocalSolutionPacks, OfficialSolutionPacks, SolutionPackReleases, SolutionPackSources,
    },
    task_worker::{self, TaskHandlerRegistry},
    telemetry::{init_metrics, init_tracing},
    usage_maintenance, workflow_runtime, workspace_deletion, workspace_export_worker,
};
use attricat_cache::QueryCache;
use secrecy::ExposeSecret;
use sqlx::postgres::PgPoolOptions;
use tokio::sync::Semaphore;
use uuid::Uuid;

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if std::env::args().nth(1).as_deref() == Some(extension_runtime::COMPILE_COMPONENT_COMMAND) {
        return extension_runtime::run_compile_command();
    }
    serve()
}

#[tokio::main]
async fn serve() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let Config {
        unknown_settings,
        telemetry,
        database,
        storage,
        mut http,
        bootstrap,
        mail,
        cache,
        agent_provider,
        extensions,
        retention,
        event_dispatcher: dispatcher_config,
        task_worker: task_worker_config,
        blueprint_migration: blueprint_migration_config,
        file_worker: _,
        file_scanning,
    } = {
        let config = Config::load()?;
        config.ensure_mail_configured()?;
        config
    };
    init_tracing(
        "attricat-api",
        telemetry.log_filter.as_deref(),
        telemetry.log_format,
        telemetry.otlp_traces_endpoint.as_deref(),
    )?;
    unknown_settings.warn();
    let metrics = init_metrics()?;
    // Containment stops new extension work, so nothing is installed either.
    let install_default_extensions = extensions.install_defaults && extensions.policy.enabled();
    extension_policy::install(extensions.policy);
    if agent_provider.is_some() {
        tracing::info!("agent provider configuration loaded");
    } else {
        tracing::info!("agents are unavailable: the llm_api_key secret is not configured");
    }

    // The file worker scans; the API holds every new upload until it has.
    let upload_scanning = file_scanning.is_some();
    if upload_scanning {
        tracing::info!("new uploads wait for a malware scan");
    }
    let database_url = database.url.expose_secret();
    let request_pool_connections = database.request_pool_connections;
    let task_pool_connections = database.task_pool_connections;
    let dispatcher_pool_connections = database.dispatcher_pool_connections;
    tracing::info!(
        request_pool_connections,
        task_pool_connections,
        dispatcher_pool_connections,
        total_database_connections = u64::from(MAINTENANCE_POOL_CONNECTIONS)
            + u64::from(request_pool_connections)
            + u64::from(task_pool_connections)
            + u64::from(dispatcher_pool_connections),
        "configured bounded database connection pools"
    );
    clear_stale_temp_files().await;
    let object_store = ready_object_store(storage).await?;
    let BootstrapConfig {
        workspace_id,
        workspace_name: bootstrap_workspace_name,
        login_identifier: bootstrap_login_identifier,
        single_workspace,
        owner_email: bootstrap_owner_email,
        owner_id: bootstrap_owner_id,
        owner_password: bootstrap_owner_password,
        demo_mode,
        sample_accounts,
        e2e_fixture,
    } = bootstrap;
    // Complete migrations and bootstrap before creating serving pools.
    // Tenant isolation is enforced by explicit repository scope/predicates;
    // no mutable per-connection role or workspace state is used.
    let maintenance_pool = PgPoolOptions::new()
        .max_connections(MAINTENANCE_POOL_CONNECTIONS)
        .connect(database_url)
        .await?;
    if database.auto_migrate {
        tracing::info!("running database migrations");
        let migration_pool = PgPoolOptions::new()
            .max_connections(MAINTENANCE_POOL_CONNECTIONS)
            .connect_with(migration_connect_options(database_url.parse()?))
            .await?;
        MIGRATOR.run(&migration_pool).await?;
        migration_pool.close().await;
    } else {
        tracing::info!(
            "automatic migrations disabled; expecting the migrate role to have completed"
        );
    }
    let bootstrap_repository =
        AttricatRepository::system(maintenance_pool.clone()).with_upload_scanning(upload_scanning);
    bootstrap_repository.ensure_builtin_permissions().await?;
    // Give every workspace its default context and system user at startup,
    // including the bootstrap workspace a migration inserts. Scope derivation
    // and request reads never provision data.
    for id in bootstrap_repository.active_workspace_ids().await? {
        bootstrap_repository.initialize_workspace(id).await?;
    }
    // The identity/membership migration consumes this durable bootstrap owner
    // record to create the initial owner grant. It is set only by deployment
    // configuration, never by a catalog request.
    bootstrap_repository
        .configure_bootstrap_workspace(
            workspace_id,
            &bootstrap_workspace_name,
            &bootstrap_owner_email,
        )
        .await?;
    bootstrap_repository
        .set_bootstrap_login_identifier(workspace_id, &bootstrap_login_identifier)
        .await
        .map_err(|error| match error {
            RepositoryError::LoginIdentifierTaken => format!(
                "ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER {bootstrap_login_identifier} is already used by another workspace"
            )
            .into(),
            error => Box::<dyn std::error::Error + Send + Sync>::from(error),
        })?;
    // The migration defines the identity/RBAC schema, but configuration is
    // available only after migrations. Bootstrap the configured owner here so
    // a fresh installation receives its initial durable owner grant.
    bootstrap_repository
        .ensure_bootstrap_workspace_owner(
            workspace_id,
            bootstrap_owner_id.unwrap_or_else(Uuid::new_v4),
            Uuid::new_v4(),
            Uuid::new_v4(),
            &bootstrap_owner_email,
        )
        .await?;
    if demo_mode {
        // Visitors share one published password, which must not open the owner.
        bootstrap_repository
            .revoke_bootstrap_owner_access(workspace_id, &bootstrap_owner_email)
            .await?;
    } else if let Some(password) = &bootstrap_owner_password {
        bootstrap_repository
            .ensure_bootstrap_local_password(
                &bootstrap_owner_email,
                password.expose_secret().to_owned(),
            )
            .await?;
    }
    let sample_logins = match bootstrap_owner_password.filter(|_| sample_accounts) {
        Some(password) => Some(
            seed_sample_accounts(
                &bootstrap_repository,
                workspace_id,
                &bootstrap_owner_email,
                password.expose_secret().to_owned(),
                demo_mode,
            )
            .await?,
        ),
        None => None,
    };
    // The browser E2E harness needs an independent principal for server-side
    // fixture setup, because login rotation deliberately invalidates a user's
    // prior browser session. This is unavailable unless both test-only values
    // are explicitly configured.
    if let Some(fixture) = e2e_fixture {
        let email = fixture.email;
        bootstrap_repository
            .ensure_bootstrap_workspace_owner(
                workspace_id,
                Uuid::new_v4(),
                Uuid::new_v4(),
                Uuid::new_v4(),
                &email,
            )
            .await?;
        bootstrap_repository
            .ensure_bootstrap_local_password(&email, fixture.password.expose_secret().to_owned())
            .await?;
    }
    // Shared cache keys are namespaced by this database's identity.
    let database_identity = bootstrap_repository.ensure_database_identity().await?;
    maintenance_pool.close().await;

    // Every workspace shares these bounded pools. Repository scope is carried
    // in explicit SQL predicates, never in mutable connection state.
    // A statement outlasting the request would keep its connection after the
    // client got its timeout, until enough of them stalled every request.
    let request_statement_timeout = http.request_timeout.as_millis().to_string();
    let request_pool = pool_metrics::pool_options()
        .max_connections(request_pool_connections)
        .after_connect(move |connection, _| {
            let timeout = request_statement_timeout.clone();
            Box::pin(async move {
                sqlx::query("SELECT set_config('statement_timeout', $1, false)")
                    .bind(timeout)
                    .execute(&mut *connection)
                    .await?;
                api::disable_jit(connection).await
            })
        })
        .connect(database_url)
        .await?;
    let task_pool = pool_metrics::pool_options()
        .max_connections(task_pool_connections)
        .after_connect(|connection, _| Box::pin(api::disable_jit(connection)))
        .connect(database_url)
        .await?;
    // The event dispatcher delivers several workspaces at once; its own pool
    // keeps that from taking connections the task workers need.
    let dispatcher_pool = pool_metrics::pool_options()
        .max_connections(dispatcher_pool_connections)
        .after_connect(|connection, _| Box::pin(api::disable_jit(connection)))
        .connect(database_url)
        .await?;

    if let Some(key) = http.two_step_credential_key {
        api::repository::use_two_step_credential_key(key);
    }
    let oidc_settings = http.oidc.take().map(|oidc| {
        api::repository::use_identity_provider_credential_key(oidc.credential_key);
        OidcSettings {
            callback_url: oidc.callback_url,
            allowed_private_hosts: oidc.allowed_private_hosts.into(),
            extra_root_certificates_pem: oidc.extra_root_certificates_pem.map(Into::into),
            starting_metadata: Default::default(),
        }
    });

    let mail_delivery = Arc::new(SmtpMailDelivery::new(
        &mail.smtp_host,
        mail.smtp_port,
        &mail.from,
        mail.smtp_username,
        mail.smtp_password
            .map(|password| password.expose_secret().to_owned()),
        &mail.smtp_tls_mode,
    )?);
    let official_registry = extensions.official_registry;
    let registry = Arc::new(
        GitHubRegistry::new()
            .map_err(|error| format!("cannot initialize extension registry: {error}"))?,
    );
    // A broken catalog stops startup rather than a customer's signup later.
    let solution_pack_catalog = match &extensions.solution_pack_catalog_dir {
        Some(directory) => SolutionPackCatalog::load(std::path::Path::new(directory))
            .map_err(|error| format!("invalid SOLUTION_PACK_CATALOG_DIR: {error}"))?,
        None => SolutionPackCatalog::default(),
    };
    let official_extension_releases: Arc<dyn OfficialExtensionReleases> =
        match extensions.local_extensions_dir {
            Some(directory) => Arc::new(LocalExtensionReleases::new(directory)),
            None => Arc::new(OfficialExtensionRegistry::new(
                registry.clone(),
                official_registry.clone(),
            )),
        };

    let solution_pack_releases: Arc<dyn SolutionPackReleases> = match extensions.local_packs_dir {
        Some(directory) => Arc::new(LocalSolutionPacks::new(directory)),
        None => Arc::new(OfficialSolutionPacks::new(
            registry.clone(),
            official_registry.clone(),
        )),
    };

    // One query cache shared by request handlers and background workers.
    // With CACHE_BACKEND=redis, replicas also share cached values and
    // extension network rate limits; Redis failures degrade to process
    // memory while the client reconnects in the background.
    let (query_cache, rate_limiter) =
        QueryCache::from_config(cache, &database_identity.to_string()).await?;
    extension_runtime::use_network_rate_limiter(rate_limiter);
    if let Some(key) = extensions.credential_key {
        api::repository::use_extension_credential_key(key);
    }
    if let Some(base) = extensions.public_file_base_url.clone() {
        extension_runtime::use_public_file_link_base(base);
    }
    if let Some(origin) = http.web_url.clone() {
        extension_runtime::use_web_url(origin);
    }
    if let Some(base) = extensions.webhook_base_url.clone() {
        extension_runtime::use_webhook_base_url(base);
    }
    if let Some(redirect_uri) = extensions.oauth_callback_url.clone() {
        let return_base = extensions.oauth_return_url.clone().unwrap_or_else(|| {
            let mut base = redirect_uri.clone();
            base.set_path("/manage/extensions/");
            base
        });
        extension_runtime::connections::use_oauth_callback(
            extension_runtime::connections::OAuthCallback {
                redirect_uri,
                return_base,
            },
        );
    }
    if let Some(path) = &extensions.private_egress_ca_file {
        let pem = std::fs::read(path)
            .map_err(|error| format!("cannot read EXTENSION_PRIVATE_EGRESS_CA_FILE: {error}"))?;
        extension_runtime::use_private_egress_certificates(pem)
            .map_err(|error| format!("EXTENSION_PRIVATE_EGRESS_CA_FILE: {error}"))?;
    }
    if let Some(egress) = &extensions.development_egress {
        let extra_root_certificates_pem = match &egress.ca_file {
            Some(path) => std::fs::read(path)
                .map_err(|error| format!("cannot read EXTENSION_DEV_EGRESS_CA_FILE: {error}"))?,
            None => Vec::new(),
        };
        tracing::warn!("development egress overrides are active; never use them in production");
        extension_runtime::use_development_egress(extension_runtime::DevelopmentEgress {
            resolve: egress.resolve.clone(),
            extra_root_certificates_pem,
        });
    }
    let task_repository = AttricatRepository::system(task_pool.clone())
        .with_cache(query_cache.clone())
        .with_upload_scanning(upload_scanning);
    // Agent provider calls are not safely resumable. On process restart mark
    // any previously running run interrupted before its task can be reclaimed.
    if agent_provider.is_some() {
        task_repository.recover_interrupted_agent_runs().await?;
    }
    let extension_runtime = ExtensionRuntime::new(
        object_store.clone(),
        ExtensionRuntimeConfig {
            compiler: ComponentCompiler::Isolated {
                executable: std::env::current_exe()?,
            },
            ..ExtensionRuntimeConfig::default()
        },
    )
    .map_err(|error| format!("invalid extension runtime configuration: {error}"))?;
    let mut task_handlers: Vec<Arc<dyn api::task_worker::TaskHandler>> = agent_provider
        .clone()
        .map(|config| {
            Arc::new(agent_worker::AgentTaskHandler::new(
                task_repository.clone(),
                config,
                object_store.clone(),
                extension_runtime.clone(),
            )) as Arc<dyn api::task_worker::TaskHandler>
        })
        .into_iter()
        .collect();
    task_handlers.push(Arc::new(extension_runtime::WasmExtensionTaskHandler::new(
        task_repository.clone(),
        extension_runtime.clone(),
    )));
    task_handlers.push(Arc::new(
        extension_runtime::ExtensionOperationTaskHandler::new(
            task_repository.clone(),
            extension_runtime.clone(),
        ),
    ));
    task_handlers.push(workflow_runtime::task_handler(task_repository.clone()));
    task_handlers.push(rule_runtime::task_handler(task_repository.clone()));
    task_handlers.push(Arc::new(
        record_import_worker::RecordImportTaskHandler::new(task_repository.clone()),
    ));
    task_handlers.push(Arc::new(
        workspace_export_worker::WorkspaceExportTaskHandler::new(
            task_repository.clone(),
            object_store.clone(),
            WorkspaceExportLimits::with_retention_days(retention.workspace_export_days),
        ),
    ));
    task_handlers.push(Arc::new(
        blueprint_migration_worker::BlueprintMigrationBatchTaskHandler::with_config(
            task_repository.clone(),
            blueprint_migration_config,
        ),
    ));

    task_handlers.push(Arc::new(
        solution_pack_install_worker::SolutionPackInstallTaskHandler::new(
            task_repository.clone(),
            SolutionPackSources {
                packs: solution_pack_releases.clone(),
                extensions: official_extension_releases.clone(),
                object_store: object_store.clone(),
            },
        ),
    ));

    let (shutdown_sender, shutdown_receiver) = tokio::sync::watch::channel(());
    // Each background loop reports when it ends. Before shutdown that means it
    // panicked, and the process would otherwise keep serving without it.
    let (loop_ended, mut ended_loops) = tokio::sync::mpsc::unbounded_channel();
    let pool_metrics = pool_metrics::start(
        ServiceProcess::Api,
        vec![
            (DatabasePool::Request, request_pool.clone()),
            (DatabasePool::Task, task_pool.clone()),
            (DatabasePool::Dispatcher, dispatcher_pool.clone()),
        ],
        shutdown_receiver.clone(),
    );
    let resource_metrics =
        resource_metrics::start(Some(task_pool.clone()), shutdown_receiver.clone());
    let maintenance_worker = maintenance::start(
        task_repository.clone(),
        object_store.clone(),
        retention,
        shutdown_receiver.clone(),
    );
    let solution_pack_housekeeping =
        solution_pack_housekeeping::start(task_repository.clone(), shutdown_receiver.clone());
    let default_extensions = install_default_extensions.then(|| {
        default_extensions::start(
            task_repository.clone(),
            object_store.clone(),
            official_extension_releases.clone(),
            shutdown_receiver.clone(),
        )
    });
    let workspace_deletion_worker = workspace_deletion::start(
        task_repository.clone(),
        object_store.clone(),
        shutdown_receiver.clone(),
    );
    let usage_maintenance =
        usage_maintenance::start(task_repository.clone(), shutdown_receiver.clone());
    // Registered kinds have atomically-enqueued producers and token-fenced
    // handlers. Unmigrated kinds remain unregistered and cannot be leased.
    let task_worker = task_worker::start(
        task_repository.clone(),
        TaskHandlerRegistry::new(task_handlers).expect("task handler kinds are unique"),
        task_worker_config,
        shutdown_receiver.clone(),
    );
    let extension_event_delivery_coordinator = extension_runtime::start_event_delivery_coordinator(
        task_repository.clone(),
        object_store.clone(),
        shutdown_receiver.clone(),
    );
    let workflow_repository = AttricatRepository::system(task_pool.clone())
        .with_cache(query_cache.clone())
        .with_upload_scanning(upload_scanning);
    let dispatcher_repository = AttricatRepository::system(dispatcher_pool.clone())
        .with_cache(query_cache.clone())
        .with_upload_scanning(upload_scanning);
    let dispatcher_handles = event_dispatcher::start(
        dispatcher_repository,
        rule_runtime::add_to_registry(workflow_runtime::add_to_registry(
            api::event_dispatcher::EventHandlerRegistry::default_handlers(),
        )),
        dispatcher_config,
        shutdown_receiver.clone(),
    );
    let workflow_worker = workflow_runtime::start_schedule_coordinator(
        workflow_repository.clone(),
        shutdown_receiver.clone(),
    );
    let rule_worker =
        rule_runtime::start_schedule_coordinator(workflow_repository, shutdown_receiver);

    let supervised_loops: Vec<_> = dispatcher_handles
        .into_iter()
        .map(|handle| ("event dispatcher", handle))
        .chain([
            ("database pool metrics", pool_metrics),
            ("resource metrics", resource_metrics),
            ("maintenance", maintenance_worker),
            ("workspace deletion", workspace_deletion_worker),
            ("solution pack housekeeping", solution_pack_housekeeping),
            ("usage maintenance", usage_maintenance),
            (
                "extension event delivery",
                extension_event_delivery_coordinator,
            ),
            ("workflow schedules", workflow_worker),
            ("rule schedules", rule_worker),
        ])
        .chain(default_extensions.map(|worker| ("default extensions", worker)))
        .map(|(name, handle)| supervise(name, handle, loop_ended.clone()))
        .collect();
    let task_worker = supervise("task worker", task_worker, loop_ended);
    let loop_failed = Arc::new(AtomicBool::new(false));
    let loop_failed_in_server = loop_failed.clone();

    let stream_control = StreamControl::new(
        http.max_event_streams,
        http.max_event_streams_per_principal,
        http.event_stream_lifetime,
    );
    let record_stream_control = StreamControl::new(
        http.max_record_streams,
        http.max_record_streams_per_principal,
        http.event_stream_lifetime,
    );
    let listener = tokio::net::TcpListener::bind(http.bind_addr).await?;
    tracing::info!(address = %listener.local_addr()?, "API listening");
    let drain_timeout = http.request_timeout + SHUTDOWN_DRAIN_MARGIN;
    let (shutdown_started, shutdown_begun) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(
        listener,
        router(AppState {
            repository: AttricatRepository::system(request_pool.clone())
                .with_cache(query_cache.clone())
                .with_upload_scanning(upload_scanning),
            agent_provider,
            official_extension_releases,
            solution_pack_releases,
            registry,
            official_registry,
            object_store,
            extension_runtime,
            file_access_policy: Arc::new(AllowFileAccess),
            mail_delivery,
            password_reset_url: mail.password_reset_url,
            workspace_invitation_url: mail.workspace_invitation_url,
            workspace_onboarding_url: mail.workspace_onboarding_url,
            cli_login_url: http.cli_login_url,
            metrics,
            max_preview_relationship_depth: http.max_preview_relationship_depth,
            max_preview_relationship_items: http.max_preview_relationship_items,
            max_record_page_size: http.max_record_page_size,
            max_incoming_relationship_page_size: http.max_incoming_relationship_page_size,
            max_relationship_facet_nodes: http.max_relationship_facet_nodes,
            max_upload_file_bytes: http.max_upload_file_bytes,
            max_upload_files: http.max_upload_files,
            data_health_cache_ttl_seconds: http.data_health_cache_ttl_seconds,
            data_health_cache: Default::default(),
            form_assist_permits: Default::default(),
            session_cookie_secure: http.session_cookie_secure,
            allow_trusted_headers: false,
            request_permits: Arc::new(Semaphore::new(http.max_concurrent_requests)),
            request_timeout: http.request_timeout,
            stream_control: stream_control.clone(),
            record_stream_control: record_stream_control.clone(),
            readiness_permits: Arc::new(Semaphore::new(READINESS_PROBE_PERMITS)),
            default_body_limit: http.default_body_limit,
            devtools_enabled: http.devtools_enabled,
            setup_mode: http.setup_mode,
            demo_mode,
            oidc: oidc_settings,
            client_ip_header: http.client_ip_header.clone(),
            solution_pack_catalog,
            operator_token: http
                .operator_api_token
                .as_ref()
                .map(|token| OperatorToken::new(token.expose_secret())),
            bootstrap_workspace_id: workspace_id,
            metrics_token: http
                .api_metrics_token
                .as_ref()
                .map(|token| OperatorToken::new(token.expose_secret())),
            sample_logins,
            client_config: ClientConfig {
                default_language: http.default_language,
                sign_in_workspace: single_workspace.then(|| bootstrap_login_identifier.clone()),
                faro: http.faro.clone().map(Into::into),
                web_url: http.web_url.clone(),
                billing_url: http.billing_url.clone(),
            },
            build_info: BuildInfo {
                version: env!("CARGO_PKG_VERSION"),
                branch: env!("ATTRICAT_BUILD_BRANCH"),
                commit: env!("ATTRICAT_BUILD_COMMIT"),
            },
            web_dist_dir: http.web_dist_dir,
        }),
    )
    .with_graceful_shutdown(async move {
        tokio::select! {
            () = shutdown_signal() => tracing::info!("shutdown signal received"),
            Some(name) = ended_loops.recv() => {
                tracing::error!(background_loop = name, "background loop ended; shutting down so the process restarts");
                loop_failed_in_server.store(true, Ordering::SeqCst);
            }
        }
        stream_control.shutdown();
        record_stream_control.shutdown();
        let _ = shutdown_sender.send(());
        let _ = shutdown_started.send(());
    })
    .into_future();
    // A client that stopped reading a download or event stream would otherwise
    // hold the server open until the process is killed, skipping the worker
    // joins and pool closes below.
    let drain_deadline = async {
        if shutdown_begun.await.is_ok() {
            tokio::time::sleep(drain_timeout).await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::select! {
        served = server => served?,
        () = drain_deadline => {
            tracing::warn!(timeout = ?drain_timeout, "connections still open after the shutdown deadline; closing them");
        }
    }
    // Every loop is joined, whatever happened to the others, so the pools below
    // close only once nothing is using them.
    let mut failures = Vec::new();
    for handle in supervised_loops {
        match handle.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) | Err(error) => failures.push(error.to_string()),
        }
    }
    match task_worker.await {
        Ok(Ok(Ok(()))) => {}
        Ok(Ok(Err(error))) => failures.push(error.to_string()),
        Ok(Err(error)) | Err(error) => failures.push(error.to_string()),
    }
    request_pool.close().await;
    task_pool.close().await;
    dispatcher_pool.close().await;

    if loop_failed.load(Ordering::SeqCst) {
        failures.push("a background loop ended before shutdown".to_owned());
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; ").into())
    }
}

/// Waits for a background loop, reporting when it ends.
fn supervise<T: Send + 'static>(
    name: &'static str,
    handle: tokio::task::JoinHandle<T>,
    ended: tokio::sync::mpsc::UnboundedSender<&'static str>,
) -> tokio::task::JoinHandle<Result<T, tokio::task::JoinError>> {
    tokio::spawn(async move {
        let result = handle.await;
        let _ = ended.send(name);
        result
    })
}

/// How long past the longest request's timeout shutdown waits for connections.
const SHUTDOWN_DRAIN_MARGIN: std::time::Duration = std::time::Duration::from_secs(5);

/// Seeds `<role>@<owner domain>` accounts that share the owner's password, so
/// demos and local development can sign in at each built-in role.
async fn seed_sample_accounts(
    repository: &SystemRepository,
    workspace_id: Uuid,
    owner_email: &str,
    password: String,
    demo: bool,
) -> Result<SampleLogins, Box<dyn std::error::Error + Send + Sync>> {
    let domain = owner_email
        .split_once('@')
        .map(|(_, domain)| domain)
        .ok_or("ATTRICAT_BOOTSTRAP_OWNER_EMAIL must be a valid email address")?;
    let mut accounts = Vec::new();
    for role in SAMPLE_ACCOUNT_ROLES {
        let email = format!("{role}@{domain}");
        // An owner configured as e.g. admin@ keeps only the owner role.
        if email == owner_email {
            continue;
        }
        repository
            .ensure_sample_account(workspace_id, &email, role)
            .await?;
        repository
            .ensure_bootstrap_local_password(&email, password.clone())
            .await?;
        accounts.push(SampleAccount {
            role: role.to_owned(),
            email,
        });
    }
    if !demo {
        accounts.push(SampleAccount {
            role: "owner".to_owned(),
            email: owner_email.to_owned(),
        });
    }
    Ok(SampleLogins {
        demo,
        login_identifier: repository.workspace_login_identifier(workspace_id).await?,
        password,
        accounts,
    })
}
