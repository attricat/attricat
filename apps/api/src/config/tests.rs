use std::{collections::HashMap, path::PathBuf};

use secrecy::ExposeSecret;

use super::*;

/// A secrets directory removed when the test ends.
struct Secrets(PathBuf);

impl Secrets {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("attricat-secrets-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        for (name, value) in files {
            fs::write(dir.join(name), value).unwrap();
        }
        Self(dir)
    }
}

impl Drop for Secrets {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn required_secrets() -> Secrets {
    Secrets::new(&[
        (secret::DATABASE_URL, "postgres://u:p@db/attricat\n"),
        (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
    ])
}

#[test]
fn production_refuses_development_mail_defaults() {
    let secrets = required_secrets();
    let error = load(&secrets, &[("SMTP_HOST", "smtp.example.com")])
        .unwrap()
        .ensure_mail_configured()
        .unwrap_err()
        .to_string();
    assert!(error.contains("MAIL_FROM") && !error.contains("SMTP_HOST"));
    load(&secrets, &[("ATTRICAT_DEVTOOLS", "true")])
        .unwrap()
        .ensure_mail_configured()
        .unwrap();
    let mail: Vec<_> = REQUIRED_MAIL_SETTINGS
        .into_iter()
        .map(|name| (name, "http://mail.example.com/x"))
        .collect();
    load(&secrets, &mail)
        .unwrap()
        .ensure_mail_configured()
        .unwrap();
}

fn load(secrets: &Secrets, vars: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let mut map: HashMap<String, String> = [
        ("S3_ENDPOINT", "http://127.0.0.1:9000"),
        ("S3_REGION", "us-east-1"),
        ("S3_BUCKET", "attricat-files"),
        ("S3_ACCESS_KEY_ID", "attricat-dev"),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .collect();
    map.insert(
        "ATTRICAT_SECRETS_DIR".to_owned(),
        secrets.0.display().to_string(),
    );
    for (name, value) in vars {
        map.insert((*name).to_owned(), (*value).to_owned());
    }
    Config::from_source(&Source::new(map))
}

#[test]
fn minimal_configuration_uses_defaults_and_reads_secret_files() {
    let secrets = required_secrets();
    let config = load(&secrets, &[]).unwrap();
    assert_eq!(
        config.database.url.expose_secret(),
        "postgres://u:p@db/attricat"
    );
    assert_eq!(
        config.database.request_pool_connections,
        REQUEST_POOL_CONNECTIONS
    );
    assert!(config.database.auto_migrate);
    assert_eq!(config.http.bind_addr.to_string(), "127.0.0.1:3000");
    assert!(config.http.session_cookie_secure);
    assert!(config.agent_provider.is_none());
    assert!(config.mail.smtp_password.is_none());
    assert_eq!(config.bootstrap.owner_email, "owner@example.test");
    assert!(!config.bootstrap.sample_accounts);
    assert_eq!(config.file_worker.poll_interval, Duration::from_millis(500));
    assert_eq!(config.file_worker.concurrency, 4);
}

#[test]
fn oidc_needs_a_callback_route_and_a_credential_key() {
    let config = load(&required_secrets(), &[]).unwrap();
    assert!(config.http.oidc.is_none());
    const CALLBACK: &str = "https://attricat.test/api/auth/oidc/callback";
    let error = load(&required_secrets(), &[("OIDC_CALLBACK_URL", CALLBACK)])
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains(secret::IDENTITY_PROVIDER_CREDENTIAL_KEY)
    );
    let with_key = |key: &str| {
        Secrets::new(&[
            (secret::DATABASE_URL, "postgres://db"),
            (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
            (secret::IDENTITY_PROVIDER_CREDENTIAL_KEY, key),
        ])
    };
    assert!(load(&with_key("c2hvcnQ="), &[("OIDC_CALLBACK_URL", CALLBACK)]).is_err());
    let key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
    assert!(
        load(
            &with_key(key),
            &[("OIDC_CALLBACK_URL", "https://attricat.test/x")]
        )
        .is_err()
    );
    let oidc = load(
        &with_key(key),
        &[
            ("OIDC_CALLBACK_URL", CALLBACK),
            (
                "OIDC_ALLOWED_PRIVATE_HOSTS",
                " IdP.corp.example , ,keycloak",
            ),
        ],
    )
    .unwrap()
    .http
    .oidc
    .unwrap();
    assert_eq!(oidc.credential_key, [1; 32]);
    assert_eq!(oidc.allowed_private_hosts, ["idp.corp.example", "keycloak"]);
}

#[test]
fn the_operator_token_is_optional_but_must_be_long() {
    let config = load(&required_secrets(), &[]).unwrap();
    assert!(config.http.operator_api_token.is_none());
    let with_token = |token: &str| {
        Secrets::new(&[
            (secret::DATABASE_URL, "postgres://db"),
            (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
            (secret::OPERATOR_API_TOKEN, token),
        ])
    };
    let error = load(&with_token("short"), &[]).err().unwrap();
    assert!(error.to_string().contains(secret::OPERATOR_API_TOKEN));
    let long = "a".repeat(OPERATOR_API_TOKEN_MIN_BYTES);
    let config = load(&with_token(&long), &[]).unwrap();
    assert!(config.http.operator_api_token.is_some());
}

#[test]
fn blank_bootstrap_owner_email_stops_startup() {
    let secrets = required_secrets();
    let error = load(&secrets, &[("ATTRICAT_BOOTSTRAP_OWNER_EMAIL", "")])
        .err()
        .unwrap();
    assert!(error.to_string().contains("ATTRICAT_BOOTSTRAP_OWNER_EMAIL"));
}

#[test]
fn required_secrets_must_be_files() {
    let secrets = Secrets::new(&[(secret::S3_SECRET_ACCESS_KEY, "s3-secret")]);
    let error = load(&secrets, &[("DATABASE_URL", "postgres://env")])
        .err()
        .unwrap();
    assert!(error.to_string().contains("database_url secret"));

    let secrets = Secrets::new(&[(secret::DATABASE_URL, "postgres://db")]);
    assert!(load(&secrets, &[]).is_err());
}

#[test]
fn secrets_in_the_environment_stop_startup() {
    let secrets = required_secrets();
    for (variable, secret) in SECRET_VARIABLES {
        let error = load(&secrets, &[(variable, "value")]).err().unwrap();
        assert!(error.to_string().contains(secret), "{error}");
    }
    // Empty template entries are unset rather than an error.
    assert!(load(&secrets, &[("LLM_API_KEY", "")]).is_ok());
}

#[test]
fn optional_secrets_configure_their_features() {
    let secrets = Secrets::new(&[
        (secret::DATABASE_URL, "postgres://db"),
        (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
        (secret::LLM_API_KEY, "llm-key\n"),
        (secret::BOOTSTRAP_OWNER_PASSWORD, "owner password"),
        (secret::SMTP_PASSWORD, "\n"),
    ]);
    let config = load(&secrets, &[("ATTRICAT_DEMO_MODE", "true")]).unwrap();
    assert!(config.agent_provider.unwrap().read_only);
    assert!(config.bootstrap.sample_accounts);
    assert_eq!(config.bootstrap.workspace_name, "Demo");
    assert_eq!(config.bootstrap.login_identifier, DEMO_LOGIN_IDENTIFIER);
    assert!(config.bootstrap.single_workspace);
    assert_eq!(
        config.bootstrap.owner_password.unwrap().expose_secret(),
        "owner password"
    );
    // An empty file is an unset secret.
    assert!(config.mail.smtp_password.is_none());
}

#[test]
fn bootstrap_sign_in_identifier_and_single_workspace_are_configurable() {
    let secrets = required_secrets();
    let config = load(&secrets, &[]).unwrap();
    assert_eq!(
        config.bootstrap.login_identifier,
        DEFAULT_BOOTSTRAP_LOGIN_IDENTIFIER
    );
    assert!(!config.bootstrap.single_workspace);
    let config = load(
        &secrets,
        &[
            ("ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER", " Acme.Example "),
            ("ATTRICAT_SINGLE_WORKSPACE", "true"),
        ],
    )
    .unwrap();
    assert_eq!(config.bootstrap.login_identifier, "acme.example");
    assert!(config.bootstrap.single_workspace);
    // An empty template entry keeps the default.
    let config = load(&secrets, &[("ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER", "")]).unwrap();
    assert_eq!(
        config.bootstrap.login_identifier,
        DEFAULT_BOOTSTRAP_LOGIN_IDENTIFIER
    );
    for invalid in ["localhost", "acme_corp.example", "-acme.example"] {
        assert!(
            load(
                &secrets,
                &[("ATTRICAT_BOOTSTRAP_LOGIN_IDENTIFIER", invalid)]
            )
            .is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn the_default_language_is_optional_but_must_be_translated() {
    let secrets = required_secrets();
    assert_eq!(load(&secrets, &[]).unwrap().http.default_language, None);
    assert_eq!(
        load(&secrets, &[("ATTRICAT_DEFAULT_LANGUAGE", " PL ")])
            .unwrap()
            .http
            .default_language,
        Some(InterfaceLanguage::Pl)
    );
    let error = load(&secrets, &[("ATTRICAT_DEFAULT_LANGUAGE", "de")])
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("en, pl"), "{error}");
}

#[test]
fn browser_telemetry_is_off_unless_a_collector_is_named() {
    let secrets = required_secrets();
    assert!(load(&secrets, &[]).unwrap().http.faro.is_none());
    let faro = load(
        &secrets,
        &[
            ("ATTRICAT_FARO_URL", "https://faro.example.test/collect/key"),
            ("ATTRICAT_FARO_ENVIRONMENT", "staging"),
        ],
    )
    .unwrap()
    .http
    .faro
    .unwrap();
    assert_eq!(faro.url, "https://faro.example.test/collect/key");
    assert_eq!(faro.environment.as_deref(), Some("staging"));
    for invalid in [
        "faro.example.test/collect",
        "ftp://faro.example.test/collect",
        "https://user:secret@faro.example.test/collect",
        "https://faro.example.test/collect?key=1",
    ] {
        assert!(
            load(&secrets, &[("ATTRICAT_FARO_URL", invalid)]).is_err(),
            "{invalid}"
        );
    }
    assert!(load(&secrets, &[("ATTRICAT_FARO_ENVIRONMENT", "staging")]).is_err());
}

#[test]
fn logs_are_text_unless_json_is_chosen() {
    let secrets = required_secrets();
    let format = |vars: &[(&str, &str)]| load(&secrets, vars).map(|c| c.telemetry.log_format);
    assert_eq!(format(&[]).unwrap(), LogFormat::Text);
    assert_eq!(
        format(&[("ATTRICAT_LOG_FORMAT", "json")]).unwrap(),
        LogFormat::Json
    );
    assert!(format(&[("ATTRICAT_LOG_FORMAT", "JSON")]).is_err());
}

#[test]
fn dependent_settings_are_validated_together() {
    let secrets = required_secrets();
    assert!(load(&secrets, &[("ATTRICAT_SAMPLE_ACCOUNTS", "true")]).is_err());
    assert!(
        load(
            &secrets,
            &[("FILE_WORKER_OPERATIONS_BIND_ADDR", "0.0.0.0:3001")]
        )
        .is_err()
    );
    assert!(
        load(
            &secrets,
            &[("SOLUTION_PACK_LOCAL_EXTENSIONS_DIR", "/tmp/x")]
        )
        .is_err()
    );
    assert!(load(&secrets, &[("CACHE_BACKEND", "redis")]).is_err());
    assert!(load(&secrets, &[("EXTENSIONS_MODE", "off")]).is_err());
    // Development egress overrides bypass the public-address check.
    assert!(
        load(
            &secrets,
            &[("EXTENSION_DEV_EGRESS_RESOLVE", "*.mock.test=127.0.0.1:9443")]
        )
        .is_err()
    );
    assert!(
        load(
            &secrets,
            &[(
                "EXTENSION_PUBLIC_FILE_BASE_URL",
                "https://attricat.test/files"
            )]
        )
        .is_err()
    );
    assert!(
        load(
            &secrets,
            &[("EXTENSION_WEBHOOK_BASE_URL", "https://attricat.test/hooks/")]
        )
        .is_err()
    );
    assert!(
        load(
            &secrets,
            &[(
                "EXTENSION_OAUTH_CALLBACK_URL",
                "https://attricat.test/callback"
            )]
        )
        .is_err()
    );
    assert!(
        load(
            &secrets,
            &[(
                "EXTENSION_OAUTH_CALLBACK_URL",
                "http://127.0.0.1:/api/public/extension-oauth/callback"
            )]
        )
        .is_err()
    );
    assert!(
        load(
            &secrets,
            &[(
                "EXTENSION_OAUTH_RETURN_URL",
                "http://127.0.0.1:/manage/extensions/"
            )]
        )
        .is_err()
    );
    assert!(
        load(
            &secrets,
            &[(
                "EXTENSION_OAUTH_RETURN_URL",
                "https://attricat.test/manage/extensions?x=1"
            )]
        )
        .is_err()
    );
}

#[test]
fn export_platform_settings_are_parsed() {
    let secrets = Secrets::new(&[
        (secret::DATABASE_URL, "postgres://db"),
        (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
        (
            secret::EXTENSION_CREDENTIAL_KEY,
            "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=\n",
        ),
    ]);
    let config = load(
        &secrets,
        &[
            ("ATTRICAT_DEVTOOLS", "true"),
            (
                "EXTENSION_DEV_EGRESS_RESOLVE",
                "*.mock.test=127.0.0.1:9443, api.mock.test=127.0.0.1:9444",
            ),
            (
                "EXTENSION_PUBLIC_FILE_BASE_URL",
                "https://attricat.test/api/public/extension-files/",
            ),
            (
                "EXTENSION_OAUTH_CALLBACK_URL",
                "https://attricat.test/api/public/extension-oauth/callback",
            ),
            (
                "EXTENSION_WEBHOOK_BASE_URL",
                "https://attricat.test/api/public/extension-webhooks/",
            ),
        ],
    )
    .unwrap();
    assert!(config.extensions.webhook_base_url.is_some());
    assert!(config.extensions.oauth_callback_url.is_some());
    assert!(config.extensions.oauth_return_url.is_none());
    assert_eq!(config.extensions.credential_key, Some([1; 32]));
    let egress = config.extensions.development_egress.unwrap();
    assert_eq!(egress.resolve.len(), 2);
    assert_eq!(egress.resolve[0].0, "*.mock.test");
    assert!(config.extensions.public_file_base_url.is_some());
    let short_key = Secrets::new(&[
        (secret::DATABASE_URL, "postgres://db"),
        (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
        (secret::EXTENSION_CREDENTIAL_KEY, "c2hvcnQ="),
    ]);
    assert!(load(&short_key, &[]).is_err());
}

#[test]
fn the_web_url_provides_every_public_url() {
    let key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
    let secrets = Secrets::new(&[
        (secret::DATABASE_URL, "postgres://db"),
        (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
        (secret::IDENTITY_PROVIDER_CREDENTIAL_KEY, key),
    ]);
    let config = load(
        &secrets,
        &[
            ("ATTRICAT_WEB_URL", "https://attricat.test"),
            ("SMTP_HOST", "smtp.example.com"),
            ("MAIL_FROM", "no-reply@attricat.test"),
        ],
    )
    .unwrap();
    config.ensure_mail_configured().unwrap();
    assert_eq!(
        config.http.web_url.as_deref(),
        Some("https://attricat.test")
    );
    let extensions = &config.extensions;
    let derived = [
        config.mail.password_reset_url.as_str(),
        &config.mail.workspace_invitation_url,
        &config.mail.workspace_onboarding_url,
        config.http.cli_login_url.as_str(),
        config.http.oidc.as_ref().unwrap().callback_url.as_str(),
        extensions.public_file_base_url.as_ref().unwrap().as_str(),
        extensions.webhook_base_url.as_ref().unwrap().as_str(),
        extensions.oauth_callback_url.as_ref().unwrap().as_str(),
    ];
    assert_eq!(
        derived,
        [
            "https://attricat.test/password-reset/confirm",
            "https://attricat.test/invitations/accept",
            "https://attricat.test/onboarding",
            "https://attricat.test/cli-login",
            "https://attricat.test/api/auth/oidc/callback",
            "https://attricat.test/api/public/extension-files/",
            "https://attricat.test/api/public/extension-webhooks/",
            "https://attricat.test/api/public/extension-oauth/callback",
        ]
    );
}

#[test]
fn explicit_urls_override_the_web_url() {
    let secrets = required_secrets();
    let webhooks = "https://hooks.attricat.test/api/public/extension-webhooks/";
    let config = load(
        &secrets,
        &[
            ("ATTRICAT_WEB_URL", "https://attricat.test/"),
            ("EXTENSION_WEBHOOK_BASE_URL", webhooks),
            ("PASSWORD_RESET_URL", "https://login.attricat.test/reset"),
        ],
    )
    .unwrap();
    assert_eq!(
        config.extensions.webhook_base_url.unwrap().as_str(),
        webhooks
    );
    assert_eq!(
        config.mail.password_reset_url,
        "https://login.attricat.test/reset"
    );
    // Without its key, provider sign-in stays off instead of stopping startup.
    assert!(config.http.oidc.is_none());
}

#[test]
fn the_web_url_is_a_bare_origin() {
    let secrets = required_secrets();
    assert!(load(&secrets, &[]).unwrap().http.web_url.is_none());
    for value in [
        "attricat.test",
        "ftp://attricat.test",
        "https://attricat.test/app",
        "https://attricat.test/?x=1",
        "https://user@attricat.test",
    ] {
        assert!(
            load(&secrets, &[("ATTRICAT_WEB_URL", value)]).is_err(),
            "{value}"
        );
    }
}

#[test]
fn misspelled_settings_are_reported_but_do_not_stop_startup() {
    let config = load(
        &required_secrets(),
        &[
            ("ATTRICAT_WEB_ULR", "https://attricat.test"),
            ("S3_REGOIN", "eu-central-1"),
            // Known, empty, shared with other software, or a service link.
            ("ATTRICAT_IMAGE", "attricat:local"),
            ("ATTRICAT_OLD_SETTING", ""),
            ("HTTP_PROXY", "http://proxy.test"),
            ("CACHE_ON_FAILURE", "true"),
            ("ATTRICAT_SERVICE_HOST", "10.0.0.1"),
            ("ATTRICAT_PORT_3000_TCP", "tcp://10.0.0.1:3000"),
        ],
    )
    .unwrap();
    assert_eq!(config.unknown_settings.0, ["ATTRICAT_WEB_ULR", "S3_REGOIN"]);
}

#[test]
fn the_configuration_reference_lists_every_setting() {
    let reference = fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/configuration.md"
    ))
    .unwrap();
    let documented: Vec<_> = reference
        .lines()
        .filter_map(|line| line.strip_prefix("| `")?.split_once('`'))
        .map(|(name, _)| name)
        .filter(|name| {
            name.contains('_')
                && name
                    .chars()
                    .all(|character| matches!(character, 'A'..='Z' | '0'..='9' | '_'))
        })
        .collect();
    for name in settings::SETTINGS {
        assert!(documented.contains(name), "{name} is not documented");
    }
    for name in documented {
        assert!(
            settings::SETTINGS.contains(&name) || settings::TOOLING_VARIABLES.contains(&name),
            "{name} is documented but not a setting"
        );
    }
}

#[test]
fn boolean_configuration_is_strict() {
    let secrets = required_secrets();
    assert!(
        !load(&secrets, &[("ATTRICAT_AUTO_MIGRATE", "false")])
            .unwrap()
            .database
            .auto_migrate
    );
    assert!(load(&secrets, &[("ATTRICAT_AUTO_MIGRATE", "TRUE")]).is_err());
}

#[test]
fn numeric_configuration_is_positive_and_bounded() {
    let secrets = required_secrets();
    let config = load(&secrets, &[("DATABASE_TASK_POOL_CONNECTIONS", "7")]).unwrap();
    assert_eq!(config.database.task_pool_connections, 7);
    for invalid in ["0", "-1", "101", "invalid"] {
        assert!(load(&secrets, &[("DATABASE_TASK_POOL_CONNECTIONS", invalid)]).is_err());
    }
    let config = load(&secrets, &[("DATABASE_DISPATCHER_POOL_CONNECTIONS", "12")]).unwrap();
    assert_eq!(config.database.dispatcher_pool_connections, 12);
    for invalid in ["0", "101", "invalid"] {
        assert!(
            load(
                &secrets,
                &[("DATABASE_DISPATCHER_POOL_CONNECTIONS", invalid)]
            )
            .is_err()
        );
    }
    let config = load(
        &secrets,
        &[
            ("EVENT_DISPATCHER_WORKSPACE_CONCURRENCY", "64"),
            ("EVENT_DISPATCHER_CLAIM_BATCH", "1"),
        ],
    )
    .unwrap();
    assert_eq!(config.event_dispatcher.workspace_concurrency(), 64);
    for (name, invalid) in [
        ("EVENT_DISPATCHER_WORKSPACE_CONCURRENCY", "0"),
        ("EVENT_DISPATCHER_WORKSPACE_CONCURRENCY", "65"),
        ("EVENT_DISPATCHER_CLAIM_BATCH", "0"),
        ("EVENT_DISPATCHER_CLAIM_BATCH", "65"),
        ("EVENT_DISPATCHER_CLAIM_BATCH", "many"),
    ] {
        assert!(
            load(&secrets, &[(name, invalid)]).is_err(),
            "{name}={invalid}"
        );
    }
    // A page of nothing would refuse or empty every request that asks for one.
    for name in [
        "FILE_WORKER_POLL_MILLISECONDS",
        "PREVIEW_MAX_RELATIONSHIP_ITEMS",
        "RECORD_MAX_PAGE_SIZE",
        "INCOMING_RELATIONSHIP_MAX_PAGE_SIZE",
        "RELATIONSHIP_FACET_MAX_NODES",
    ] {
        for invalid in ["0", "n/a"] {
            assert!(
                load(&secrets, &[(name, invalid)]).is_err(),
                "{name}={invalid}"
            );
        }
    }
    let config = load(&secrets, &[("FILE_WORKER_CONCURRENCY", "32")]).unwrap();
    assert_eq!(config.file_worker.concurrency, 32);
    for invalid in ["0", "33", "invalid"] {
        assert!(load(&secrets, &[("FILE_WORKER_CONCURRENCY", invalid)]).is_err());
    }
    assert!(load(&secrets, &[("HTTP_MAX_CONCURRENT_REQUESTS", "0")]).is_err());
}

#[test]
fn two_step_login_and_client_addresses_are_optional() {
    let secrets = required_secrets();
    let config = load(&secrets, &[]).unwrap();
    assert!(config.http.two_step_credential_key.is_none());
    assert!(config.http.client_ip_header.is_none());

    // `AQEB…` is 32 bytes of 1.
    let key = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=";
    let with_key = Secrets::new(&[
        (secret::DATABASE_URL, "postgres://db"),
        (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
        (secret::TWO_STEP_CREDENTIAL_KEY, key),
    ]);
    let config = load(
        &with_key,
        &[("TRUSTED_CLIENT_IP_HEADER", "X-Forwarded-For")],
    )
    .unwrap();
    assert_eq!(config.http.two_step_credential_key, Some([1; 32]));
    assert_eq!(
        config.http.client_ip_header.unwrap().as_str(),
        "x-forwarded-for"
    );

    let short_key = Secrets::new(&[
        (secret::DATABASE_URL, "postgres://db"),
        (secret::S3_SECRET_ACCESS_KEY, "s3-secret"),
        (secret::TWO_STEP_CREDENTIAL_KEY, "c2hvcnQ="),
    ]);
    let error = |result: Result<Config, ConfigError>| match result {
        Ok(_) => panic!("the configuration should be refused"),
        Err(error) => error.to_string(),
    };
    assert!(error(load(&short_key, &[])).contains("two_step_credential_key"));
    assert!(
        error(load(
            &secrets,
            &[("TRUSTED_CLIENT_IP_HEADER", "not a header")]
        ))
        .contains("TRUSTED_CLIENT_IP_HEADER")
    );
}

#[test]
fn malware_scanning_is_off_unless_a_scanner_is_named() {
    let secrets = required_secrets();
    assert!(load(&secrets, &[]).unwrap().file_scanning.is_none());
    assert!(
        load(&secrets, &[("FILE_SCANNER", "none")])
            .unwrap()
            .file_scanning
            .is_none()
    );
    let scanning = load(
        &secrets,
        &[
            ("FILE_SCANNER", "clamd"),
            ("FILE_SCAN_CLAMD_ADDRESS", "clamav:3310"),
        ],
    )
    .unwrap()
    .file_scanning
    .unwrap();
    let FileScannerConfig::Clamd { address } = scanning.scanner;
    assert_eq!(address, "clamav:3310");
    assert_eq!(
        scanning.timeout,
        crate::file_worker::DEFAULT_MALWARE_SCAN_TIMEOUT
    );
    let timeout = load(
        &secrets,
        &[
            ("FILE_SCANNER", "clamd"),
            ("FILE_SCAN_CLAMD_ADDRESS", "clamav:3310"),
            ("FILE_SCAN_TIMEOUT_SECONDS", "5"),
        ],
    )
    .unwrap()
    .file_scanning
    .unwrap()
    .timeout;
    assert_eq!(timeout, Duration::from_secs(5));
    for (vars, message) in [
        (&[("FILE_SCANNER", "clamd")][..], "FILE_SCAN_CLAMD_ADDRESS"),
        (
            &[("FILE_SCANNER", "virustotal")][..],
            "FILE_SCANNER must be",
        ),
        (
            &[("FILE_SCAN_CLAMD_ADDRESS", "clamav:3310")][..],
            "need FILE_SCANNER=clamd",
        ),
        (
            &[
                ("FILE_SCANNER", "clamd"),
                ("FILE_SCAN_CLAMD_ADDRESS", "clamav:3310"),
                ("FILE_SCAN_TIMEOUT_SECONDS", "0"),
            ][..],
            "FILE_SCAN_TIMEOUT_SECONDS",
        ),
    ] {
        let error = load(&secrets, vars).err().unwrap().to_string();
        assert!(error.contains(message), "{error}");
    }
}
