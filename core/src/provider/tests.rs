use futures::future::BoxFuture;
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use crate::{
    cache::CachePolicy,
    collect::git::{
        GitCollection, RepoCommits, RepoHistory, resolve_git_repos_from_roots,
        resolve_git_repos_with_home_root,
    },
    diagnostics,
    model::{
        ActivityEntry, CollectMode, CollectOptions, CollectedBatch, ConnectionId, GitEntry,
        IdentityEvidence, IncompleteReason, ProviderProblem, RemoteIdentity, Source, SupportedOs,
    },
    provider::{
        connection::{Connection, ConnectionLocation, ConnectionValues},
        current_os,
        git::{GIT_DIRS, GitConfig, GitProvider, default_git_root_with_lookup},
        provider_adapter::ProviderAdapter,
        provider_check_result::ProviderCheckResult,
        provider_config::{
            ConfigBinding, ConfigSource, ProviderConfig, ProviderConfigKey, ProviderConfigResolve,
            ProviderConfigShape, ProviderConfigValueType, parse_config_list,
            provider_config_key_accepts,
        },
        provider_context::ProviderContext,
        provider_registry,
        provider_runtime::{ProviderRuntime, start_check_with, with_startup_timeout},
    },
};
use strum::IntoEnumIterator;
use tempfile::tempdir;

#[test]
fn registry_includes_all_builtin_providers() {
    let ids = provider_registry()
        .iter()
        .map(|adapter| adapter.id())
        .collect::<Vec<_>>();
    for source in Source::iter() {
        assert_eq!(crate::provider::adapter(&source).id(), source);
    }

    assert_eq!(
        ids,
        vec![
            Source::Git,
            Source::Gitlab,
            Source::Github,
            Source::Jira,
            Source::Outlook,
            Source::System,
            Source::Calendar,
            Source::Figma,
        ]
    );
}

#[test]
fn outlook_and_system_declare_windows_and_macos_support() {
    let adapters = provider_registry();
    let desktop_native = adapters
        .iter()
        .filter(|adapter| matches!(adapter.id(), Source::Outlook | Source::System))
        .collect::<Vec<_>>();

    assert!(
        desktop_native
            .iter()
            .all(|adapter| adapter.supported_os() == [SupportedOs::Windows, SupportedOs::Macos])
    );
}

#[derive(Default)]
struct TestConfigSource {
    values: std::collections::BTreeMap<String, String>,
}

impl ConfigSource for TestConfigSource {
    fn get(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }
}

/// A Git connection with these values.
fn test_connection(config: TestConfigSource) -> Connection {
    Connection::new(
        ConnectionId::new(Source::Git, "default"),
        "Git",
        ConnectionLocation::Local,
        ConnectionValues::new(
            config
                .values
                .into_iter()
                .map(|(key, value)| (key, Some(value)))
                .collect(),
        ),
    )
}

struct TestProvider {
    supported_os: &'static [SupportedOs],
    requirements: &'static [ProviderConfigKey],
    startup_result: ProviderCheckResult,
    calls: Arc<AtomicUsize>,
}

fn noop_resolve(_context: &mut ProviderContext) -> anyhow::Result<()> {
    Ok(())
}

impl ProviderAdapter for TestProvider {
    fn id(&self) -> Source {
        Source::Git
    }

    fn description(&self) -> &'static str {
        "A source for tests"
    }

    fn supported_os(&self) -> &'static [SupportedOs] {
        self.supported_os
    }

    fn config_binding(&self) -> Option<ConfigBinding> {
        Some(ConfigBinding {
            requirements: self.requirements,
            resolve: noop_resolve,
        })
    }

    fn startup_check(&self, _context: ProviderContext) -> BoxFuture<'_, ProviderCheckResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let result = self.startup_result.clone();
        Box::pin(async move { result })
    }

    fn collect(
        &self,
        _options: CollectOptions,
        _context: ProviderContext,
    ) -> BoxFuture<'_, anyhow::Result<CollectedBatch>> {
        Box::pin(async { unreachable!("collect is not exercised in provider runtime tests") })
    }
}

#[tokio::test]
async fn missing_required_config_skips_startup_check() {
    static REQUIRED_KEYS: &[ProviderConfigKey] = &[ProviderConfigKey::required(
        "TEST_KEY",
        ProviderConfigValueType::String,
    )];

    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = ProviderRuntime::inspect(
        Arc::new(TestProvider {
            supported_os: &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux],
            requirements: REQUIRED_KEYS,
            startup_result: ProviderCheckResult::available(),
            calls: Arc::clone(&calls),
        }),
        &test_connection(TestConfigSource::default()),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!runtime.info().usable);
    assert_eq!(
        runtime.info().reason.as_deref(),
        Some("Git is not configured")
    );
    assert_eq!(runtime.info().problem, Some(ProviderProblem::NotConfigured));
}

#[tokio::test]
async fn unsupported_os_is_derived_from_provider_metadata() {
    let unsupported_os = match current_os() {
        SupportedOs::Windows => &[SupportedOs::Linux][..],
        SupportedOs::Macos => &[SupportedOs::Windows][..],
        SupportedOs::Linux => &[SupportedOs::Windows][..],
    };
    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = ProviderRuntime::inspect(
        Arc::new(TestProvider {
            supported_os: unsupported_os,
            requirements: &[],
            startup_result: ProviderCheckResult::available(),
            calls: Arc::clone(&calls),
        }),
        &test_connection(TestConfigSource::default()),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(runtime.info().reason.as_deref(), Some("OS not supported"));
    assert_eq!(runtime.info().problem, Some(ProviderProblem::Unsupported));
}

#[tokio::test]
async fn startup_check_runs_with_resolved_config() {
    static REQUIRED_KEYS: &[ProviderConfigKey] = &[ProviderConfigKey::required(
        "TEST_KEY",
        ProviderConfigValueType::String,
    )];

    let calls = Arc::new(AtomicUsize::new(0));
    let mut config = TestConfigSource::default();
    config
        .values
        .insert("TEST_KEY".to_string(), "configured".to_string());

    let runtime = ProviderRuntime::inspect(
        Arc::new(TestProvider {
            supported_os: &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux],
            requirements: REQUIRED_KEYS,
            startup_result: ProviderCheckResult::available(),
            calls: Arc::clone(&calls),
        }),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(runtime.info().usable);
    assert_eq!(runtime.info().problem, None);
}

#[tokio::test]
async fn invalid_typed_config_skips_startup_check() {
    static REQUIRED_KEYS: &[ProviderConfigKey] = &[ProviderConfigKey::required(
        "TEST_URL",
        ProviderConfigValueType::Url,
    )];

    let calls = Arc::new(AtomicUsize::new(0));
    let mut config = TestConfigSource::default();
    config
        .values
        .insert("TEST_URL".to_string(), "not-a-url".to_string());

    let runtime = ProviderRuntime::inspect(
        Arc::new(TestProvider {
            supported_os: &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux],
            requirements: REQUIRED_KEYS,
            startup_result: ProviderCheckResult::available(),
            calls: Arc::clone(&calls),
        }),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!runtime.info().usable);
    assert_eq!(
        runtime.info().reason.as_deref(),
        Some("TEST_URL must be a url")
    );
}

#[tokio::test]
async fn strict_bool_config_rejects_non_true_false_values() {
    static REQUIRED_KEYS: &[ProviderConfigKey] = &[ProviderConfigKey::required(
        "TEST_BOOL",
        ProviderConfigValueType::Bool,
    )];

    let calls = Arc::new(AtomicUsize::new(0));
    let mut config = TestConfigSource::default();
    config
        .values
        .insert("TEST_BOOL".to_string(), "1".to_string());

    let runtime = ProviderRuntime::inspect(
        Arc::new(TestProvider {
            supported_os: &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux],
            requirements: REQUIRED_KEYS,
            startup_result: ProviderCheckResult::available(),
            calls: Arc::clone(&calls),
        }),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert!(!runtime.info().usable);
    assert_eq!(
        runtime.info().reason.as_deref(),
        Some("TEST_BOOL must be a bool")
    );
}

#[derive(Debug, Clone)]
struct TypedTestConfig {
    value: String,
}

static TYPED_KEYS: &[ProviderConfigKey] = &[ProviderConfigKey::required(
    "TYPED_KEY",
    ProviderConfigValueType::String,
)];

impl ProviderConfigResolve for TypedTestConfig {
    fn requirements() -> &'static [ProviderConfigKey] {
        TYPED_KEYS
    }

    fn from_config(config: &ProviderConfig) -> anyhow::Result<Self> {
        Ok(Self {
            value: config.require(TYPED_KEYS[0])?.to_string(),
        })
    }
}

impl TypedTestConfig {
    fn binding() -> ConfigBinding {
        ConfigBinding::of::<Self>()
    }
}

struct TypedTestProvider {
    calls: Arc<AtomicUsize>,
}

impl ProviderAdapter for TypedTestProvider {
    fn id(&self) -> Source {
        Source::Git
    }

    fn description(&self) -> &'static str {
        "A source for tests"
    }

    fn supported_os(&self) -> &'static [SupportedOs] {
        &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux]
    }

    fn config_binding(&self) -> Option<ConfigBinding> {
        Some(TypedTestConfig::binding())
    }

    fn startup_check(&self, context: ProviderContext) -> BoxFuture<'_, ProviderCheckResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            let config = context
                .config::<TypedTestConfig>()
                .expect("typed config should be resolved");
            assert_eq!(config.value, "hello");
            ProviderCheckResult::available()
        })
    }

    fn collect(
        &self,
        _options: CollectOptions,
        _context: ProviderContext,
    ) -> BoxFuture<'_, anyhow::Result<CollectedBatch>> {
        Box::pin(async { unreachable!() })
    }
}

#[tokio::test]
async fn typed_config_is_available_in_startup_check() {
    let calls = Arc::new(AtomicUsize::new(0));
    let mut config = TestConfigSource::default();
    config
        .values
        .insert("TYPED_KEY".to_string(), "hello".to_string());

    let runtime = ProviderRuntime::inspect(
        Arc::new(TypedTestProvider {
            calls: Arc::clone(&calls),
        }),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(runtime.info().usable);
}

crate::provider_config! {
    struct MacroBoolConfig {
        flag => TEST_MACRO_BOOL_FLAG "Flag": Bool,
    }
}

crate::provider_config! {
    struct MacroDefaultStringConfig {
        value => TEST_MACRO_DEFAULT_VALUE "Value": String = "fallback",
    }
}

#[test]
fn provider_config_macro_bool_defaults_to_false() {
    let _ = MacroBoolConfig::binding();
    let source = TestConfigSource::default();
    let config = ProviderConfig::resolve(&source, MacroBoolConfig::requirements());
    let parsed = MacroBoolConfig::from_config(&config).expect("macro bool config should parse");
    assert!(!parsed.flag);
}

#[test]
fn provider_config_macro_default_string_is_used_when_missing() {
    let _ = MacroDefaultStringConfig::binding();
    let source = TestConfigSource::default();
    let config = ProviderConfig::resolve(&source, MacroDefaultStringConfig::requirements());
    let parsed =
        MacroDefaultStringConfig::from_config(&config).expect("macro default config should parse");
    assert_eq!(parsed.value, "fallback");
}

#[test]
fn provider_config_macro_generates_expected_key_metadata() {
    assert_eq!(TEST_MACRO_BOOL_FLAG.name, "TEST_MACRO_BOOL_FLAG");
    assert!(!std::hint::black_box(TEST_MACRO_BOOL_FLAG.required));
    assert_eq!(
        TEST_MACRO_BOOL_FLAG.value_type(),
        ProviderConfigValueType::Bool
    );

    assert_eq!(TEST_MACRO_DEFAULT_VALUE.name, "TEST_MACRO_DEFAULT_VALUE");
    assert!(!std::hint::black_box(TEST_MACRO_DEFAULT_VALUE.required));
    assert_eq!(
        TEST_MACRO_DEFAULT_VALUE.value_type(),
        ProviderConfigValueType::String
    );
}

#[test]
fn windows_git_default_root_prefers_user_profile() {
    let root = default_git_root_with_lookup(SupportedOs::Windows, |key| match key {
        "USERPROFILE" => Some(r"C:\Users\me".into()),
        _ => None,
    });

    assert_eq!(root, Some(PathBuf::from(r"C:\Users\me")));
}

#[test]
fn unix_git_default_root_uses_home() {
    let macos_root = default_git_root_with_lookup(SupportedOs::Macos, |key| match key {
        "HOME" => Some("/Users/me".into()),
        _ => None,
    });
    let linux_root = default_git_root_with_lookup(SupportedOs::Linux, |key| match key {
        "HOME" => Some("/home/me".into()),
        _ => None,
    });

    assert_eq!(macos_root, Some(PathBuf::from("/Users/me")));
    assert_eq!(linux_root, Some(PathBuf::from("/home/me")));
}

#[test]
fn unix_git_default_root_does_not_fall_back_to_root() {
    let root = default_git_root_with_lookup(SupportedOs::Linux, |_| None);
    assert_eq!(root, None);
}

#[test]
fn git_resolution_uses_home_discovery_when_dirs_are_unset() {
    let tmp = tempdir().expect("tempdir");
    let home_root = tmp.path().join("home");
    let nested_repo = home_root.join("workspace").join("nested-repo");

    std::fs::create_dir_all(nested_repo.join(".git")).expect("nested repo");

    let repos = resolve_git_repos_with_home_root(&GitConfig { dirs: None }, Some(home_root))
        .expect("home discovery should succeed");

    assert_eq!(repos, vec![nested_repo]);
}

#[test]
fn git_repo_resolution_accepts_repo_paths_and_search_roots() {
    let tmp = tempdir().expect("tempdir");
    let direct_repo = tmp.path().join("direct-repo");
    let nested_root = tmp.path().join("workspace");
    let nested_repo = nested_root.join("nested-repo");
    let duplicate_root = nested_repo.clone();

    std::fs::create_dir_all(direct_repo.join(".git")).expect("direct repo");
    std::fs::create_dir_all(nested_repo.join(".git")).expect("nested repo");

    let repos = resolve_git_repos_from_roots(&[
        direct_repo.clone(),
        nested_root,
        duplicate_root,
        tmp.path().join("missing"),
    ]);

    assert_eq!(repos, vec![direct_repo, nested_repo]);
}

fn run_git(repo: &std::path::Path, args: &[&str]) {
    let output = crate::tests::git_command(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_git_repo() -> tempfile::TempDir {
    let dir = tempdir().expect("tempdir");
    run_git(dir.path(), &["init"]);
    run_git(dir.path(), &["checkout", "-b", "main"]);
    dir
}

#[tokio::test]
async fn git_provider_is_unavailable_when_no_repositories_are_found() {
    let empty_root = tempdir().expect("tempdir");
    let mut config = TestConfigSource::default();
    config.values.insert(
        "GIT_DIRS".to_string(),
        empty_root.path().display().to_string(),
    );

    let runtime = ProviderRuntime::inspect(
        Arc::new(GitProvider),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert!(!runtime.info().usable);
    assert_eq!(runtime.info().problem, Some(ProviderProblem::NoData));
    assert!(runtime.info().recheckable);
}

/// A WSL connection in a `config.toml` read off Windows can never be checked: it is unsupported,
/// and "Check again" is not offered.
#[cfg(not(target_os = "windows"))]
#[tokio::test]
async fn git_wsl_connection_off_windows_is_unsupported() {
    let connection = Connection::new(
        ConnectionId::new(Source::Git, "ubuntu"),
        "Ubuntu",
        ConnectionLocation::Wsl("Ubuntu".to_string()),
        ConnectionValues::default(),
    );

    let runtime = ProviderRuntime::inspect(
        Arc::new(GitProvider),
        &connection,
        &crate::vault::Secrets::none(),
    )
    .await;

    assert!(!runtime.info().usable);
    assert_eq!(runtime.info().problem, Some(ProviderProblem::Unsupported));
    assert!(!runtime.info().recheckable);
}

/// A folder the OS refuses to list is a permission to grant, not a folder without repositories.
#[cfg(unix)]
#[tokio::test]
async fn git_provider_names_a_folder_it_may_not_read() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempdir().expect("tempdir");
    let closed = root.path().join("closed");
    std::fs::create_dir(&closed).unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o000)).unwrap();
    let mut config = TestConfigSource::default();
    config
        .values
        .insert("GIT_DIRS".to_string(), closed.display().to_string());

    let runtime = ProviderRuntime::inspect(
        Arc::new(GitProvider),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(
        runtime.info().problem,
        Some(ProviderProblem::PermissionDenied)
    );
}

#[tokio::test]
async fn git_provider_is_available_when_a_repository_can_be_opened() {
    let repo = init_git_repo();
    let mut config = TestConfigSource::default();
    config
        .values
        .insert("GIT_DIRS".to_string(), repo.path().display().to_string());

    let runtime = ProviderRuntime::inspect(
        Arc::new(GitProvider),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert!(runtime.info().usable);
}

#[tokio::test]
async fn git_provider_is_unavailable_when_discovered_repositories_are_invalid() {
    let invalid_root = tempdir().expect("tempdir");
    fs::create_dir_all(invalid_root.path().join(".git")).expect("fake git dir");

    let mut config = TestConfigSource::default();
    config.values.insert(
        "GIT_DIRS".to_string(),
        invalid_root.path().display().to_string(),
    );

    let runtime = ProviderRuntime::inspect(
        Arc::new(GitProvider),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert!(!runtime.info().usable);
    assert!(
        runtime
            .info()
            .reason
            .as_deref()
            .is_some_and(|reason| reason.starts_with("No readable repositories found:"))
    );
}

#[test]
fn git_repo_discovery_skips_dependency_build_and_cache_folders() {
    let tmp = tempdir().expect("tempdir");
    let kept = tmp.path().join("code").join("app");
    std::fs::create_dir_all(kept.join(".git")).expect("kept repo");
    let skipped = [
        "node_modules",
        "AppData",
        ".direnv",
        "target",
        ".cache",
        ".cargo",
        ".rustup",
        ".Trash",
    ];
    for name in skipped {
        std::fs::create_dir_all(tmp.path().join("code").join(name).join("pkg").join(".git"))
            .expect("skipped repo");
    }
    // A repository is read whatever its name; the walk only does not go into such a folder.
    let named_target = tmp.path().join("target");
    std::fs::create_dir_all(named_target.join(".git")).expect("repo named target");

    let repos = resolve_git_repos_from_roots(&[tmp.path().to_path_buf()]);

    assert_eq!(repos, vec![kept, named_target]);
}

#[test]
fn git_home_discovery_skips_the_systems_and_media_folders_of_the_home_only() {
    let tmp = tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    for dir in [
        "Library",
        ".local/share",
        "Pictures",
        "Music",
        "Movies",
        "Videos",
    ] {
        std::fs::create_dir_all(home.join(dir).join("nested").join(".git")).expect("home repo");
    }
    // Elsewhere those names are folders like any other.
    let kept = home.join("code").join("Music").join("player");
    std::fs::create_dir_all(kept.join(".git")).expect("kept repo");
    let local = home.join(".local").join("src").join("tool");
    std::fs::create_dir_all(local.join(".git")).expect("local repo");

    let repos = resolve_git_repos_with_home_root(&GitConfig { dirs: None }, Some(home))
        .expect("home discovery should succeed");

    assert_eq!(repos, vec![local, kept]);
}

#[tokio::test]
async fn git_provider_accepts_quoted_paths_from_windows_copy_as_path() {
    let repo = init_git_repo();
    let mut config = TestConfigSource::default();
    config.values.insert(
        "GIT_DIRS".to_string(),
        format!("\"{}\"", repo.path().display()),
    );

    let runtime = ProviderRuntime::inspect(
        Arc::new(GitProvider),
        &test_connection(config),
        &crate::vault::Secrets::none(),
    )
    .await;

    assert!(runtime.info().usable, "{:?}", runtime.info().reason);
}

#[tokio::test]
async fn startup_checks_that_hang_report_a_timeout() {
    let result = with_startup_timeout(
        std::future::pending::<ProviderCheckResult>(),
        std::time::Duration::from_millis(10),
    )
    .await;

    assert_eq!(
        result.outcome.status(),
        crate::model::ProviderStatus::Unavailable
    );
    assert_eq!(result.outcome.problem(), Some(ProviderProblem::TimedOut));
    assert_eq!(
        result.identity,
        crate::model::IdentityEvidence::None,
        "a check that timed out read nothing"
    );
    assert!(
        result
            .outcome
            .reason()
            .is_some_and(|reason| reason.starts_with("Startup check timed out"))
    );
}

#[test]
fn only_remote_api_providers_opt_into_the_disk_cache() {
    use crate::provider::provider_registry;

    let cached: Vec<Source> = provider_registry()
        .iter()
        .filter(|adapter| adapter.cache_policy().is_some())
        .map(|adapter| adapter.id())
        .collect();

    assert_eq!(
        cached,
        [Source::Gitlab, Source::Github, Source::Jira, Source::Figma]
    );
}

#[test]
fn cache_fingerprint_separates_accounts_but_ignores_secrets() {
    const KEYS: &[ProviderConfigKey] = &[
        ProviderConfigKey::required("URL", ProviderConfigValueType::Url),
        ProviderConfigKey::required("USER", ProviderConfigValueType::String),
        ProviderConfigKey::required("TOKEN", ProviderConfigValueType::Password),
    ];
    let fingerprint = |url: &str, user: &str, token: &str| {
        let mut source = TestConfigSource::default();
        source.values.insert("URL".into(), url.into());
        source.values.insert("USER".into(), user.into());
        source.values.insert("TOKEN".into(), token.into());
        ProviderConfig::resolve(&source, KEYS).fingerprint(KEYS)
    };
    let url = "https://gitlab.example";

    assert_eq!(
        fingerprint(url, "alice", "one"),
        fingerprint(url, "alice", "two")
    );
    assert_ne!(
        fingerprint(url, "alice", "one"),
        fingerprint(url, "bob", "one")
    );
    // The endpoint counts, not its spelling; a context path is part of it.
    assert_eq!(
        fingerprint("https://GitLab.Example:443/git//", "alice", "one"),
        fingerprint("https://gitlab.example/git", "alice", "one")
    );
    assert_ne!(
        fingerprint("https://gitlab.example/git", "alice", "one"),
        fingerprint(url, "alice", "one")
    );
    assert_ne!(
        fingerprint("https://gitlab.example:8443", "alice", "one"),
        fingerprint(url, "alice", "one")
    );
    for credentials in [
        "https://me:secret@gitlab.example",
        "https://me@gitlab.example",
        "https://gitlab.example/?private_token=secret",
        "https://gitlab.example/#secret",
    ] {
        assert_eq!(
            fingerprint(credentials, "alice", "one"),
            Err("URL"),
            "{credentials}"
        );
    }

    const LIST_KEYS: &[ProviderConfigKey] =
        &[ProviderConfigKey::optional("URLS", ProviderConfigValueType::Url).list_of()];
    let list = |urls: &str| {
        let mut source = TestConfigSource::default();
        source.values.insert("URLS".into(), urls.into());
        ProviderConfig::resolve(&source, LIST_KEYS).fingerprint(LIST_KEYS)
    };
    assert_eq!(
        list(r#"["https://A.example/", "https://b.example"]"#),
        list(r#"["https://a.example", "https://b.example//"]"#)
    );
    assert_eq!(
        list(r#"["https://a.example", "https://b.example/?private_token=secret"]"#),
        Err("URLS")
    );
}

static CACHED_KEYS: &[ProviderConfigKey] = &[
    ProviderConfigKey::required("URL", ProviderConfigValueType::Url),
    ProviderConfigKey::required("TOKEN", ProviderConfigValueType::Password),
];

type FetchLog = std::sync::Mutex<Vec<(CollectOptions, bool)>>;

/// A remote kind with the day cache, whose check names `identity` and whose collect counts
/// its calls.
struct CachedTestProvider {
    identity: IdentityEvidence,
    fetches: Arc<AtomicUsize>,
}

impl ProviderAdapter for CachedTestProvider {
    fn id(&self) -> Source {
        Source::Jira
    }

    fn description(&self) -> &'static str {
        "A cached source for tests"
    }

    fn supported_os(&self) -> &'static [SupportedOs] {
        &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux]
    }

    fn config_binding(&self) -> Option<ConfigBinding> {
        Some(ConfigBinding {
            requirements: CACHED_KEYS,
            resolve: noop_resolve,
        })
    }

    fn cache_policy(&self) -> Option<CachePolicy> {
        Some(CachePolicy {
            recent_ttl: std::time::Duration::from_secs(60 * 60),
            settled_ttl: std::time::Duration::from_secs(60 * 60),
            ..CachePolicy::api()
        })
    }

    fn startup_check(&self, _context: ProviderContext) -> BoxFuture<'_, ProviderCheckResult> {
        let result = ProviderCheckResult::available().with_identity(self.identity.clone());
        Box::pin(async move { result })
    }

    fn collect(
        &self,
        options: CollectOptions,
        context: ProviderContext,
    ) -> BoxFuture<'_, anyhow::Result<CollectedBatch>> {
        assert_eq!(context.identity(), &self.identity);
        if let Some(log) = context.collection_state::<FetchLog>() {
            log.lock()
                .unwrap()
                .push((options, context.fetches_recent_days().unwrap()));
        }
        self.fetches.fetch_add(1, Ordering::SeqCst);
        // One entry three days into the span, as a collector makes it: not yet stamped.
        let entry = ActivityEntry::System(crate::model::SystemEntry {
            source: crate::model::SystemTag,
            connection: crate::model::ConnectionName::unstamped(),
            id: "unlock".to_string(),
            entry_type: crate::model::SystemEntryType::Unlock,
            timestamp: (options.start + chrono::Duration::days(3)).into(),
            label: "Unlocked".to_string(),
        });
        let mut batch = CollectedBatch::from(vec![entry]);
        batch
            .omissions
            .record_day(options.start.date_naive(), IncompleteReason::SourceLimit);
        Box::pin(async move { Ok(batch) })
    }

    fn annotate<'a>(
        &'a self,
        _entries: &'a mut [ActivityEntry],
        context: ProviderContext,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            assert_eq!(context.identity(), &self.identity);
        })
    }
}

fn verified(id: &str) -> IdentityEvidence {
    IdentityEvidence::Verified(RemoteIdentity {
        id: id.to_string(),
        username: Some(format!("{id}-name")),
    })
}

async fn cached_runtime(
    name: &str,
    url: &str,
    token: &str,
    identity: IdentityEvidence,
) -> (ProviderRuntime, Arc<AtomicUsize>) {
    let fetches = Arc::new(AtomicUsize::new(0));
    let connection = Connection::new(
        ConnectionId::new(Source::Jira, name),
        "Jira",
        ConnectionLocation::Local,
        ConnectionValues::new(
            [("URL", url), ("TOKEN", token)]
                .into_iter()
                .map(|(key, value)| (key.to_string(), Some(value.to_string())))
                .collect(),
        ),
    );
    let adapter = CachedTestProvider {
        identity,
        fetches: fetches.clone(),
    };
    let runtime = ProviderRuntime::inspect(
        Arc::new(adapter),
        &connection,
        &crate::vault::Secrets::none(),
    )
    .await;
    assert!(runtime.usable());
    (runtime, fetches)
}

#[tokio::test]
async fn each_chunk_receives_the_decision_for_all_days_being_fetched() {
    let dir = tempdir().unwrap();
    let (runtime, _) =
        cached_runtime("wide", "https://jira.example", "token-1", verified("alice")).await;
    let log = Arc::new(FetchLog::default());
    let start = chrono::Utc::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    let range = |first, end| CollectOptions {
        start: start + chrono::TimeDelta::days(first),
        end: start + chrono::TimeDelta::days(end),
    };
    runtime
        .collect_in(
            dir.path(),
            range(-1, 94),
            CollectMode::Normal,
            Some(log.clone()),
        )
        .await
        .unwrap();
    assert_eq!(
        *log.lock().unwrap(),
        [(range(2, 94), true), (range(-1, 2), true)]
    );

    // Extend on both sides, keeping yesterday and today warm.
    log.lock().unwrap().clear();
    runtime
        .collect_in(
            dir.path(),
            range(-7, 95),
            CollectMode::Normal,
            Some(log.clone()),
        )
        .await
        .unwrap();
    assert_eq!(
        *log.lock().unwrap(),
        [(range(94, 95), false), (range(-7, -1), false)]
    );
}

#[tokio::test]
async fn an_uncached_collection_prepares_the_original_instants() {
    let dir = tempdir().unwrap();
    let (runtime, _) = cached_runtime(
        "direct",
        "https://jira.example",
        "token-1",
        IdentityEvidence::None,
    )
    .await;
    let log = Arc::new(FetchLog::default());
    let request = last_week();
    runtime
        .collect_in(dir.path(), request, CollectMode::Normal, Some(log.clone()))
        .await
        .unwrap();
    assert_eq!(*log.lock().unwrap(), [(request, true)]);
    assert!(file_names(dir.path()).is_empty());
}

#[test]
fn the_recent_day_window_uses_utc_midnight_and_an_exclusive_end() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
    let day = chrono::TimeDelta::days(1);
    let tick = chrono::TimeDelta::nanoseconds(1);
    let start = today.and_hms_opt(0, 0, 0).unwrap().and_utc();
    for (from, to, expected) in [
        (start - day - tick, start - day, false),
        (start - day - tick, start - day + tick, true),
        (start - day, start, true),
        (start, start + day, true),
        (start + day, start + day + tick, false),
    ] {
        let request = CollectOptions {
            start: from,
            end: to,
        };
        let prepare = ProviderContext::default().prepare_collection(None, request, today);
        let context = prepare(&[request.utc_days()]);
        assert_eq!(context.fetches_recent_days(), Some(expected), "{request:?}");
    }
}

fn last_week() -> CollectOptions {
    let end = chrono::Utc::now();
    CollectOptions {
        start: end - chrono::Duration::days(7),
        end,
    }
}

fn file_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn collectors_receive_the_startup_checks_identity_evidence() {
    for identity in [verified("alice"), IdentityEvidence::None] {
        let dir = tempdir().unwrap();
        let (runtime, fetches) =
            cached_runtime("work", "https://jira.example", "token-1", identity).await;
        let request = last_week();
        let batch = runtime
            .collect_in(dir.path(), request, CollectMode::Normal, None)
            .await
            .unwrap();
        assert!(fetches.load(Ordering::SeqCst) > 0);
        assert_eq!(
            batch.omissions.0[&request.start.date_naive()],
            [IncompleteReason::SourceLimit].into()
        );
    }
}

#[tokio::test]
async fn a_nameless_github_answer_never_starts_collection() {
    use crate::{
        provider::remote_api::test_server::{Reply, TestServer},
        runtime::report::Slot,
    };

    let server = TestServer::start(|_| Reply::json(200, r#"{"login":"jdoe"}"#));
    let connection = Connection::new(
        ConnectionId::new(Source::Github, "nameless-account"),
        "Example GitHub",
        ConnectionLocation::Local,
        ConnectionValues::new(
            [
                ("GITHUB_URL".into(), Some(server.url.clone())),
                ("GITHUB_TOKEN".into(), Some("example-token".into())),
            ]
            .into(),
        ),
    );
    let runtime = ProviderRuntime::inspect(
        crate::provider::adapter(&Source::Github).clone(),
        &connection,
        &crate::vault::Secrets::none(),
    )
    .await;
    let report = crate::collect_runtimes(last_week(), std::slice::from_ref(&runtime)).await;

    assert!(matches!(report.slots.as_slice(), [(_, Slot::Skipped)]));
    assert_eq!(runtime.info().problem, Some(ProviderProblem::Failed));
    assert_eq!(runtime.identity(), &IdentityEvidence::None);
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path(), "/api/v3/user");
}

#[tokio::test]
async fn annotation_receives_the_verified_identity_from_the_startup_check() {
    let identity = verified("alice");
    let (runtime, _) =
        cached_runtime("work", "https://jira.example", "token-1", identity.clone()).await;
    assert_eq!(runtime.identity(), &identity);
    runtime.annotate(&mut []).await;
}

/// B4: the cache scope is the safe fingerprint and the verified principal. Pinned, so a change
/// that would make every user refetch, or mix principals, shows here.
#[tokio::test]
async fn the_cache_file_is_named_by_the_endpoint_and_the_verified_principal() {
    let url = "https://jira.example/jira";
    let (runtime, _) = cached_runtime("work", url, "token-1", verified("JIRAUSER1")).await;
    let scope = runtime.cache_scope().unwrap();

    assert_eq!(
        crate::cache::file_name(runtime.id(), scope),
        "jira-work-dd1291907c1aaadf.json"
    );
    let (other, _) = cached_runtime("work", url, "token-1", verified("JIRAUSER2")).await;
    assert_ne!(other.cache_scope().unwrap(), scope);
    let (spelled, _) = cached_runtime(
        "work",
        "https://JIRA.example/jira/",
        "token-2",
        verified("JIRAUSER1"),
    )
    .await;
    assert_eq!(spelled.cache_scope().unwrap(), scope);
}

/// The stated guarantee: the cache is per principal, not per token. Two tokens of one account
/// share a file; another account behind the same URL gets its own.
#[tokio::test]
async fn two_tokens_of_one_principal_share_a_cache_file_and_two_principals_do_not() {
    let dir = tempdir().unwrap();
    let url = "https://jira.example";
    for (token, identity) in [
        ("token-1", verified("alice")),
        ("token-2", verified("alice")),
        ("token-3", verified("bob")),
    ] {
        let (runtime, _) = cached_runtime("default", url, token, identity).await;
        runtime
            .collect_in(dir.path(), last_week(), CollectMode::Normal, None)
            .await
            .unwrap();
    }

    assert_eq!(
        file_names(dir.path()).len(),
        2,
        "{:?}",
        file_names(dir.path())
    );
    // The second token of alice found her days and fetched nothing.
    let (again, fetches) = cached_runtime("default", url, "token-2", verified("alice")).await;
    again
        .collect_in(dir.path(), last_week(), CollectMode::Normal, None)
        .await
        .unwrap();
    assert_eq!(fetches.load(Ordering::SeqCst), 0);
}

/// Entries are stamped with their connection before they are cached or returned: no entry with
/// an empty connection is stored or sent.
#[tokio::test]
async fn entries_are_stamped_before_the_cache_stores_them() {
    let dir = tempdir().unwrap();
    let (runtime, _) =
        cached_runtime("work", "https://jira.example", "token-1", verified("alice")).await;

    let entries = runtime
        .collect_in(dir.path(), last_week(), CollectMode::Normal, None)
        .await
        .unwrap()
        .entries;

    assert!(!entries.is_empty());
    assert!(
        entries
            .iter()
            .all(|entry| entry.connection() == Some("work"))
    );
    let stored = fs::read_to_string(dir.path().join(&file_names(dir.path())[0])).unwrap();
    assert!(stored.contains(r#""connection":"work""#), "{stored}");
    assert!(!stored.contains(r#""connection":"""#), "{stored}");
}

/// Without a verified principal, or with credentials in the URL, a connection is collected
/// directly: no file is read or written and no log line holds the credential.
#[tokio::test]
async fn uncached_connections_touch_no_file_and_log_no_credential() {
    let cases = [
        ("unchecked", "https://jira.example", IdentityEvidence::None),
        (
            "userinfo",
            "https://me:pa55word@jira.example",
            verified("alice"),
        ),
        (
            "query",
            "https://jira.example/?private_token=pa55word",
            verified("alice"),
        ),
    ];
    for (name, url, identity) in cases {
        let dir = tempdir().unwrap();
        let (runtime, fetches) = cached_runtime(name, url, "token-1", identity).await;

        runtime
            .collect_in(dir.path(), last_week(), CollectMode::Normal, None)
            .await
            .unwrap();
        runtime
            .collect_in(dir.path(), last_week(), CollectMode::Normal, None)
            .await
            .unwrap();

        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0, "{name}");
        assert_eq!(fetches.load(Ordering::SeqCst), 2, "{name}: both collect");
        let scope = runtime.id().to_string();
        let lines: Vec<String> = diagnostics::entries()
            .into_iter()
            .filter(|entry| entry.scope == scope)
            .map(|entry| entry.message)
            .collect();
        assert!(
            lines.iter().any(|line| line.starts_with("Not cached: ")),
            "{name}: {lines:?}"
        );
        assert!(
            lines.iter().all(|line| !line.contains("pa55word")),
            "{name}: {lines:?}"
        );
        assert!(
            lines.iter().all(|line| !line.contains("cache ")),
            "{name}: no cache file was tried: {lines:?}"
        );
    }
}

#[test]
fn config_lists_read_json_arrays_and_comma_lists() {
    assert_eq!(
        parse_config_list(r#"["C:\\a, b", " D:\\c "]"#),
        ["C:\\a, b", "D:\\c"]
    );
    assert_eq!(parse_config_list(r#" "C:\a" , ,D:\b"#), ["C:\\a", "D:\\b"]);
    assert!(parse_config_list("[]").is_empty());
}

struct MapSource(Vec<(&'static str, &'static str)>);

impl ConfigSource for MapSource {
    fn get(&self, key: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| value.to_string())
    }
}

fn git_config(values: Vec<(&'static str, &'static str)>) -> anyhow::Result<GitConfig> {
    GitConfig::from_config(&ProviderConfig::resolve(&MapSource(values), &[GIT_DIRS]))
}

#[test]
fn git_config_tells_unset_lists_from_empty_ones() {
    // An empty value is unset, so the default applies.
    assert_eq!(git_config(vec![("GIT_DIRS", "")]).unwrap().dirs, None);
    // A saved empty list means none.
    assert_eq!(
        git_config(vec![("GIT_DIRS", "[]")]).unwrap().dirs,
        Some(Vec::new())
    );
}

#[test]
fn list_keys_validate_every_item_against_their_value_type() {
    let ports = ProviderConfigKey::optional("TEST_PORTS", ProviderConfigValueType::Int).list_of();

    assert_eq!(
        ports.shape,
        ProviderConfigShape::List(ProviderConfigValueType::Int)
    );
    assert_eq!(ports.shape.to_string(), "list of int");
    assert!(provider_config_key_accepts(ports, "80, 443"));
    assert!(provider_config_key_accepts(ports, r#"["80","443"]"#));
    assert!(!provider_config_key_accepts(ports, "80,https"));
    assert_eq!(
        GIT_DIRS.shape,
        ProviderConfigShape::List(ProviderConfigValueType::String)
    );
}

#[test]
fn reads_wsl_folders() {
    assert_eq!(
        crate::provider::git::parse_wsl_dir(" ~/projects/ ").unwrap(),
        "~/projects"
    );
    assert_eq!(
        crate::provider::git::parse_wsl_dir("/home/nixos/trn/atlas/").unwrap(),
        "/home/nixos/trn/atlas"
    );
    assert_eq!(crate::provider::git::parse_wsl_dir("~").unwrap(), "~");
    assert_eq!(crate::provider::git::parse_wsl_dir("/").unwrap(), "/");
}

#[test]
fn rejects_folders_that_are_not_linux_paths() {
    assert!(crate::provider::git::parse_wsl_dir("C:/work/repo").is_err());
    assert!(crate::provider::git::parse_wsl_dir("relative/path").is_err());
    assert!(crate::provider::git::parse_wsl_dir("~user").is_err());
}

fn commit(hash: &str, author: &str) -> ActivityEntry {
    ActivityEntry::Git(GitEntry::new(
        "repo".to_string(),
        hash.to_string(),
        "message".to_string(),
        author.to_string(),
        Some("main".to_string()),
        "2026-03-05T09:00:00Z".into(),
    ))
}

fn hashes(results: &[(ConnectionId, Vec<ActivityEntry>)]) -> Vec<Vec<&str>> {
    results
        .iter()
        .map(|(_, entries)| {
            entries
                .iter()
                .map(|entry| match entry {
                    ActivityEntry::Git(git) => git.id.as_str(),
                    other => panic!("unexpected entry {other:?}"),
                })
                .collect()
        })
        .collect()
}

/// Records what a connection found whose repository has `email` set.
fn record_email(collection: &GitCollection, email: &str) {
    collection.record(&RepoCommits {
        repos: vec![RepoHistory {
            label: "repo".to_string(),
            email: Some(email.to_string()),
            entries: Vec::new(),
        }],
        ..RepoCommits::default()
    });
}

#[tokio::test]
async fn a_provisional_git_pass_keeps_a_subset_and_logs_nothing() {
    // Scopes this test's log lines, so other tests' lines do not count.
    let scope = ConnectionId::new(Source::Git, "provisional-pass");
    let logged = || {
        diagnostics::entries()
            .into_iter()
            .filter(|entry| entry.scope == "git/provisional-pass")
            .map(|entry| entry.message)
            .collect::<Vec<_>>()
    };
    let first = (
        ConnectionId::new(Source::Git, "first"),
        vec![
            commit("a1", "me@example.com"),
            commit("b2", "alias@example.com"),
        ],
    );
    let second = (
        ConnectionId::new(Source::Git, "second"),
        vec![
            commit("a1", "me@example.com"),
            commit("c3", "alias@example.com"),
        ],
    );

    diagnostics::in_connection(scope, async {
        let state = GitProvider.collection_state();
        let collection = state.as_ref().unwrap().downcast_ref().unwrap();

        record_email(collection, "me@example.com");
        let provisional = GitProvider.finish_kind(state.as_ref(), vec![first.clone()], false);
        assert_eq!(hashes(&provisional), [["a1"]]);
        assert_eq!(logged(), Vec::<String>::new());

        record_email(collection, "alias@example.com");
        let complete = GitProvider.finish_kind(state.as_ref(), vec![first, second], true);
        assert_eq!(hashes(&complete), [vec!["a1", "b2"], vec!["c3"]]);
        assert_eq!(
            logged(),
            [
                "Keeping commits by alias@example.com, me@example.com",
                "Showed 1 commits once that more than one clone holds",
            ]
        );
    })
    .await;
}

fn stash(stash_commit: &str, author: &str) -> ActivityEntry {
    ActivityEntry::Git(GitEntry::stash(
        "repo".to_string(),
        stash_commit.to_string(),
        author.to_string(),
        crate::model::GitStash {
            message: None,
            base: "a1".to_string(),
        },
        "2026-03-05T10:00:00Z".into(),
    ))
}

/// Stashes are kept by their author as commits are, in both passes; a stash is one
/// repository's own, so it is never taken for another connection's commit.
#[test]
fn the_git_passes_keep_the_users_own_stashes() {
    let first = (
        ConnectionId::new(Source::Git, "first"),
        vec![
            commit("a1", "me@example.com"),
            stash("s1", "me@example.com"),
            stash("s2", "other@example.com"),
        ],
    );
    let second = (
        ConnectionId::new(Source::Git, "second"),
        vec![stash("a1", "me@example.com")],
    );

    let state = GitProvider.collection_state();
    let collection = state.as_ref().unwrap().downcast_ref().unwrap();
    record_email(collection, "me@example.com");
    for complete in [false, true] {
        let kept = GitProvider.finish_kind(
            state.as_ref(),
            vec![first.clone(), second.clone()],
            complete,
        );
        assert_eq!(hashes(&kept), [vec!["a1", "s1"], vec!["a1"]], "{complete}");
    }
}

#[test]
fn a_check_that_reports_a_problem_is_a_failure() {
    assert_eq!(
        ProviderCheckResult::degraded("slow").outcome.problem(),
        Some(ProviderProblem::Failed)
    );
    assert_eq!(
        ProviderCheckResult::unavailable("down").outcome.problem(),
        Some(ProviderProblem::Failed)
    );
    assert_eq!(ProviderCheckResult::available().outcome.problem(), None);
}

#[test]
fn debug_output_of_configs_and_contexts_never_shows_a_token() {
    use crate::provider::gitlab::{GITLAB_TOKEN, GITLAB_URL, GITLAB_USER, GitLabConfig};

    let source = MapSource(vec![
        ("GITLAB_URL", "https://gitlab.example.com"),
        ("GITLAB_TOKEN", "glpat-secret-token"),
        ("GITLAB_USER", "jane"),
    ]);
    let requirements = [GITLAB_URL, GITLAB_TOKEN, GITLAB_USER];
    let config = ProviderConfig::resolve(&source, &requirements);
    let typed = GitLabConfig::from_config(&config).unwrap();
    let mut context = ProviderContext::resolve(&source, &requirements);
    context.with_typed::<GitLabConfig>().unwrap();

    for debug in [
        format!("{config:?}"),
        format!("{typed:?}"),
        format!("{context:?}"),
        format!("{context:#?}"),
    ] {
        assert!(!debug.contains("glpat-secret-token"), "{debug}");
    }
    // What is no secret stays readable.
    let typed = format!("{typed:?}");
    assert!(
        typed.contains("https://gitlab.example.com") && typed.contains("jane"),
        "{typed}"
    );
}

#[test]
fn debug_output_shows_no_secret_in_urls_or_values_being_saved() {
    use crate::{
        collect::calendar::feed_location,
        model::{ProviderConfigSaveValueDto, ProviderConfigValueDto},
        provider::gitlab::{GITLAB_TOKEN, GITLAB_URL, GITLAB_USER, GitLabConfig},
    };

    let source = MapSource(vec![
        (
            "GITLAB_URL",
            "https://jane:url-password@gitlab.example.com/sub?private_token=query-secret#fragment-secret",
        ),
        ("GITLAB_TOKEN", "glpat-secret-token"),
        ("GITLAB_USER", "jane"),
    ]);
    let config = GitLabConfig::from_config(&ProviderConfig::resolve(
        &source,
        &[GITLAB_URL, GITLAB_TOKEN, GITLAB_USER],
    ))
    .unwrap();
    let saved = ProviderConfigSaveValueDto {
        key: "GITLAB_TOKEN".to_string(),
        value: Some(ProviderConfigValueDto::Text(
            "glpat-replacement".to_string(),
        )),
    };
    let list = ProviderConfigValueDto::List(vec!["list-secret".to_string()]);
    let feed = feed_location("https://calendar.example.com/private/feed-secret/basic.ics").unwrap();

    for debug in [
        format!("{config:?}"),
        format!("{saved:?}"),
        format!("{list:?}"),
        format!("{feed:?}"),
    ] {
        for secret in [
            "url-password",
            "query-secret",
            "fragment-secret",
            "glpat-",
            "list-secret",
            "feed-secret",
        ] {
            assert!(!debug.contains(secret), "{debug}");
        }
    }
    assert!(format!("{config:?}").contains("https://gitlab.example.com/sub"));
    assert!(format!("{feed:?}").contains("calendar.example.com"));
}

/// Every problem but another OS can be checked again; a connection without a problem has
/// nothing to check again.
#[test]
fn recheckable_follows_the_problem() {
    use crate::provider::{provider_check_result::CheckOutcome, source_failure::ClassifiedProblem};
    let degraded = |problem: ProviderProblem| CheckOutcome::Degraded {
        problem: ClassifiedProblem::plain(problem),
        reason: "slow".to_string(),
    };
    let unavailable = |problem: ProviderProblem| CheckOutcome::Unavailable {
        problem: ClassifiedProblem::plain(problem),
        reason: "down".to_string(),
    };
    assert!(!CheckOutcome::Available.recheckable());
    for problem in [
        ProviderProblem::TimedOut,
        ProviderProblem::NotConfigured,
        ProviderProblem::Refused,
        ProviderProblem::ScopeMissing,
        ProviderProblem::Unreachable,
        ProviderProblem::Failed,
        ProviderProblem::CollectionFailed,
    ] {
        assert!(degraded(problem).recheckable(), "{problem:?}");
        assert!(unavailable(problem).recheckable(), "{problem:?}");
    }
    assert!(!unavailable(ProviderProblem::Unsupported).recheckable());
    assert!(!degraded(ProviderProblem::Unsupported).recheckable());
}

/// `recheckable` is always on the wire, `false` too: the dashboard refuses a source without it,
/// which would close its stream.
#[test]
fn recheckable_is_sent_even_when_false() {
    use crate::model::common::{provider_info::ProviderInfo, provider_status::ProviderStatus};
    for recheckable in [false, true] {
        let info = ProviderInfo {
            connection: ConnectionId::new(Source::Git, "default"),
            label: "Git".to_string(),
            wsl_distro: None,
            status: ProviderStatus::Available,
            usable: true,
            supported_os: vec![SupportedOs::Macos],
            reason: None,
            problem: None,
            recheckable,
            fix_action: None,
            checked_at: "2026-03-25T10:00:00Z".to_string(),
        };

        let wire = serde_json::to_value(&info).unwrap();

        assert_eq!(wire["recheckable"], serde_json::json!(recheckable));
        assert!(wire.get("fixAction").is_none());
        assert!(
            serde_json::from_value::<ProviderInfo>(wire.clone())
                .unwrap()
                .fix_action
                .is_none()
        );
        let mut without = wire.clone();
        without.as_object_mut().unwrap().remove("recheckable");
        assert!(serde_json::from_value::<ProviderInfo>(without).is_err());
    }
}

/// A configured kind's check gets its typed settings from the runtime; a context the runtime
/// did not resolve says so as `notConfigured`, with the cause, instead of a made-up message.
#[tokio::test]
async fn a_check_without_resolved_settings_is_not_configured() {
    for source in [Source::Git, Source::Gitlab, Source::Jira, Source::Calendar] {
        let result = crate::provider::adapter(&source)
            .startup_check(crate::provider::provider_context::ProviderContext::default())
            .await;
        assert_eq!(
            result.outcome.problem(),
            Some(ProviderProblem::NotConfigured),
            "{source}"
        );
    }
}

/// Every kind's config with each secret set to `{marker}-{KEY}` and every other key to a value
/// of its type.
fn sample_values(keys: &[ProviderConfigKey], marker: &str) -> ConnectionValues {
    let sample = |value_type| match value_type {
        ProviderConfigValueType::Password => unreachable!("secrets get the marker"),
        ProviderConfigValueType::String => "sample",
        ProviderConfigValueType::Bool => "true",
        ProviderConfigValueType::Int => "7",
        ProviderConfigValueType::Email => "jane@example.test",
        ProviderConfigValueType::Url => "https://example.test/path",
    };
    ConnectionValues::new(
        keys.iter()
            .map(|key| {
                let value = if key.is_secret() {
                    format!("{marker}-{}", key.name)
                } else {
                    sample(key.value_type()).to_string()
                };
                let value = match key.shape {
                    ProviderConfigShape::Single(_) => value,
                    ProviderConfigShape::List(_) => {
                        crate::provider::provider_config::encode_config_list(&[value])
                    }
                };
                (key.name.to_string(), Some(value))
            })
            .collect(),
    )
}

/// The registry's secrets (`ProviderConfigKey::is_secret`, the one rule) never reach a cache
/// fingerprint, the settings snapshot or a `Debug` print, whichever kind declares them.
#[test]
fn no_declared_secret_reaches_a_fingerprint_the_snapshot_or_debug() {
    let mut secret_kinds = Vec::new();
    for adapter in provider_registry() {
        let Some(binding) = adapter.config_binding() else {
            continue;
        };
        let keys = binding.requirements;
        if !keys.iter().any(|key| key.is_secret()) {
            continue;
        }
        secret_kinds.push(adapter.id());
        let first = sample_values(keys, "first-secret");
        let second = sample_values(keys, "second-secret");

        let fingerprint = |values: &ConnectionValues| {
            ProviderConfig::resolve(values, keys)
                .fingerprint(keys)
                .expect("sample URLs are cacheable")
        };
        assert_eq!(
            fingerprint(&first),
            fingerprint(&second),
            "{}",
            adapter.id()
        );

        let mut context = ProviderContext::resolve(&first, keys);
        (binding.resolve)(&mut context).expect("sample values resolve");
        let debug = format!("{context:?}");
        assert!(!debug.contains("typed: None"), "{debug}");
        assert!(!debug.contains("first-secret"), "{debug}");

        let connection = Connection::new(
            ConnectionId {
                source: adapter.id(),
                name: "one".to_string(),
            },
            "One",
            ConnectionLocation::default(),
            first,
        );
        let snapshot = crate::settings::view::build_snapshot(
            &[connection],
            &current_os(),
            "r1".to_string(),
            &crate::vault::Secrets::none(),
        );
        let json = serde_json::to_string(&snapshot).unwrap();
        assert!(json.contains("\"connection\""), "{json}");
        assert!(!json.contains("first-secret"), "{json}");
    }
    assert_eq!(
        secret_kinds,
        [
            Source::Gitlab,
            Source::Github,
            Source::Jira,
            Source::Calendar,
            Source::Figma
        ]
    );
}

/// A secret is bound to its server's origin and to Jira's TLS setting (`[binds]`), and only a
/// kind with a secret has keys it is bound to.
#[test]
fn binding_keys_are_the_server_addresses_and_jiras_tls_setting() {
    let mut binding = Vec::new();
    for adapter in provider_registry() {
        let keys = adapter.config_requirements();
        let binds: Vec<_> = keys
            .iter()
            .filter(|key| key.binds)
            .map(|key| key.name)
            .collect();
        if !binds.is_empty() {
            assert!(keys.iter().any(|key| key.is_secret()), "{}", adapter.id());
        }
        binding.extend(binds);
    }
    assert_eq!(
        binding,
        ["GITLAB_URL", "GITHUB_URL", "JIRA_URL", "JIRA_INSECURE"]
    );
}

/// GitLab whose check passes only with the token it was meant to get, for the opening tests.
struct OpenedTokenCheck;

impl ProviderAdapter for OpenedTokenCheck {
    fn id(&self) -> Source {
        Source::Gitlab
    }

    fn description(&self) -> &'static str {
        "GitLab for tests"
    }

    fn supported_os(&self) -> &'static [SupportedOs] {
        &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux]
    }

    fn config_binding(&self) -> Option<ConfigBinding> {
        Some(crate::provider::gitlab::GitLabConfig::binding())
    }

    fn startup_check(&self, context: ProviderContext) -> BoxFuture<'_, ProviderCheckResult> {
        let token = context
            .config::<crate::provider::gitlab::GitLabConfig>()
            .map(|config| config.token.clone());
        Box::pin(async move {
            match token {
                Ok(token) if token == "glpat-test-0000" => ProviderCheckResult::available(),
                _ => ProviderCheckResult::unavailable_as(ProviderProblem::Failed, "wrong token"),
            }
        })
    }

    fn collect(
        &self,
        _options: CollectOptions,
        _context: ProviderContext,
    ) -> BoxFuture<'_, anyhow::Result<CollectedBatch>> {
        Box::pin(async { Ok(CollectedBatch::default()) })
    }
}

/// A GitLab connection whose token is sealed with `key` for its URL.
fn sealed_gitlab(key: &crate::vault::DataKey) -> Connection {
    use crate::provider::connection::{StoredSecret, StoredValue};
    use crate::vault::{StoreKind, sealed};
    let mut values = std::collections::BTreeMap::new();
    for (name, value) in [
        ("GITLAB_URL", "https://gitlab.example.test"),
        ("GITLAB_USER", "jane"),
    ] {
        values.insert(name.to_string(), Some(StoredValue::Text(value.to_string())));
    }
    let binding =
        sealed::Binding::of(&Source::Gitlab, &ConnectionValues::stored(values.clone())).unwrap();
    let token = sealed::seal(
        key,
        StoreKind::Os,
        crate::provider::gitlab::GITLAB_TOKEN,
        &binding,
        "glpat-test-0000",
    )
    .unwrap();
    values.insert(
        "GITLAB_TOKEN".to_string(),
        Some(StoredValue::Sealed(StoredSecret::Sealed(token))),
    );
    Connection::new(
        "gitlab/work".parse().unwrap(),
        "Work",
        ConnectionLocation::Local,
        ConnectionValues::stored(values),
    )
}

/// The token is opened before the check's own timeout starts: a keychain dialog the user takes
/// half a minute over is no slow server. Meanwhile the connection says what it waits for, and
/// the check gets the opened token.
#[tokio::test(start_paused = true)]
async fn a_sealed_token_is_opened_before_the_check_timeout_starts() {
    use crate::vault::{DataKey, FrontEnd, KEY_LEN, MemoryStore, SecretStore, Secrets, StoreKind};
    let key = DataKey::from_slice(&[1; KEY_LEN]).unwrap();
    let os = Arc::new(MemoryStore::holding(StoreKind::Os, key.clone()));
    let gate = os.hold_reads();
    let file: Arc<dyn SecretStore> = Arc::new(MemoryStore::new(StoreKind::File));
    let secrets = Secrets::with_stores(
        FrontEnd::Desktop,
        Some((os.clone() as Arc<dyn SecretStore>, None)),
        (file, None),
    );
    let connection = sealed_gitlab(&key);

    let (checking, check) = start_check_with(Arc::new(OpenedTokenCheck), &connection, &secrets);
    assert_eq!(checking.status, crate::model::ProviderStatus::Checking);
    assert!(checking.reason.is_some(), "it says it waits for the store");
    let check = tokio::spawn(check);
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    gate.release();
    let runtime = check.await.unwrap();
    assert!(runtime.usable(), "{:?}", runtime.info());

    // Once the key is held, a check waits for nothing.
    let (checking, _) = start_check_with(Arc::new(OpenedTokenCheck), &connection, &secrets);
    assert_eq!(checking.reason, None);
}

/// A token whose store gave no key leaves the connection `secretUnavailable`, which can be
/// checked again, without running its check.
#[tokio::test]
async fn a_token_without_its_key_is_secret_unavailable() {
    use crate::vault::{
        DataKey, FrontEnd, KEY_LEN, MemoryStore, SecretStore, Secrets, StoreCall, StoreErrorKind,
        StoreKind,
    };
    let key = DataKey::from_slice(&[1; KEY_LEN]).unwrap();
    let os = Arc::new(MemoryStore::holding(StoreKind::Os, key.clone()));
    os.fail_next(StoreCall::Read, StoreErrorKind::Refused);
    let file: Arc<dyn SecretStore> = Arc::new(MemoryStore::new(StoreKind::File));
    let secrets = Secrets::with_stores(
        FrontEnd::Desktop,
        Some((os.clone() as Arc<dyn SecretStore>, None)),
        (file, None),
    );
    let runtime =
        ProviderRuntime::inspect(Arc::new(OpenedTokenCheck), &sealed_gitlab(&key), &secrets).await;
    assert_eq!(
        runtime.info().problem,
        Some(ProviderProblem::SecretUnavailable)
    );
    assert!(runtime.info().recheckable);
    assert!(!runtime.usable());
}

#[test]
fn a_data_center_jira_connection_keeps_its_pre_cloud_fingerprint() {
    use crate::provider::jira::JiraConfig;
    use crate::provider::provider_config::ProviderConfigResolve;

    let keys = JiraConfig::requirements();
    let fingerprint = |values: &[(&str, &str)]| {
        let mut source = TestConfigSource::default();
        for (key, value) in values {
            source.values.insert((*key).into(), (*value).into());
        }
        ProviderConfig::resolve(&source, keys)
            .fingerprint(keys)
            .unwrap()
    };
    let url = ("JIRA_URL", "https://jira.example.org/jira/");
    let token = ("JIRA_TOKEN", "example-token");
    // The values 0.0.x hashed before the email existed: `JIRA_URL=…\nJIRA_INSECURE=…\n`.
    assert_eq!(fingerprint(&[url, token]), 0xac0a_8b1d_d9a8_e50c);
    assert_eq!(
        fingerprint(&[url, token, ("JIRA_INSECURE", "true")]),
        0x1b92_fff6_2912_dd38
    );
    assert_eq!(
        fingerprint(&[url, token, ("JIRA_EMAIL", "  ")]),
        0xac0a_8b1d_d9a8_e50c,
        "a blank email is none"
    );
    assert_ne!(
        fingerprint(&[url, token, ("JIRA_EMAIL", "someone@example.com")]),
        0xac0a_8b1d_d9a8_e50c,
        "an email joins the fingerprint"
    );
}

/// A GitHub token sealed for a self-hosted server whose URL was then removed by hand does not
/// open for github.com, the empty URL's default: the connection is not configured and its
/// check, the only place a `GitHubApi` is built, never runs, so the token goes nowhere.
#[tokio::test]
async fn a_token_whose_self_hosted_url_was_removed_is_never_sent() {
    use crate::{
        provider::{
            connection::{StoredSecret, StoredValue},
            github::{GITHUB_TOKEN, GitHubConfig},
        },
        vault::{
            DataKey, FrontEnd, KEY_LEN, MemoryStore, SecretStore, Secrets, StoreKind,
            opening::{Unopened, open_connection},
            sealed::{Binding, Unopenable, seal},
        },
    };
    let key = DataKey::from_slice(&[1; KEY_LEN]).unwrap();
    let self_hosted = Binding::of(
        &Source::Github,
        &ConnectionValues::new(
            [(
                "GITHUB_URL".to_owned(),
                Some("https://ghe.example.test".to_owned()),
            )]
            .into(),
        ),
    )
    .unwrap();
    let sealed = seal(
        &key,
        StoreKind::Os,
        GITHUB_TOKEN,
        &self_hosted,
        "github-test-0000",
    )
    .unwrap();
    let values = ConnectionValues::stored(
        [(
            "GITHUB_TOKEN".to_owned(),
            Some(StoredValue::Sealed(StoredSecret::Sealed(sealed))),
        )]
        .into(),
    );
    let connection = Connection::new(
        "github/work".parse().unwrap(),
        "Work",
        ConnectionLocation::Local,
        values,
    );
    let file: Arc<dyn SecretStore> = Arc::new(MemoryStore::new(StoreKind::File));
    let secrets = Secrets::with_stores(
        FrontEnd::Desktop,
        Some((
            Arc::new(MemoryStore::holding(StoreKind::Os, key)) as Arc<dyn SecretStore>,
            None,
        )),
        (file, None),
    );

    let unopened = open_connection(&Source::Github, connection.values(), &secrets)
        .await
        .unwrap_err();
    assert!(
        matches!(
            unopened,
            Unopened::Unopenable {
                why: Unopenable::OtherAddress,
                ..
            }
        ),
        "{unopened:?}"
    );

    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = ProviderRuntime::inspect(
        Arc::new(TestProvider {
            supported_os: &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux],
            requirements: GitHubConfig::binding().requirements,
            startup_result: ProviderCheckResult::available(),
            calls: Arc::clone(&calls),
        }),
        &connection,
        &secrets,
    )
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(runtime.info().problem, Some(ProviderProblem::NotConfigured));
    assert!(!runtime.usable());
}

/// A GitHub URL the file holds as a table is skipped with a warning, but it is not unset: the
/// public server's default never stands in for it. The token is bound to no address, the URL is
/// a missing key, and the connection is not configured: its check, the only place a `GitHubApi`
/// is built, never runs, so the token goes nowhere.
#[tokio::test]
async fn an_unreadable_github_url_is_never_the_public_server() {
    use crate::{
        provider::github::{GITHUB_URL, GitHubConfig},
        settings::ConfigFile,
        vault::{
            Secrets,
            sealed::{Binding, BindingError},
        },
    };
    let file = ConfigFile::parse(
        "config.toml",
        b"[[github]]\nname = 'work'\nurl = { host = 'ghe.example.test' }\ntoken = 'github-test-0000'\n",
    )
    .unwrap();
    let connection = file.connections().connections.into_iter().next().unwrap();
    let values = connection.values();
    assert!(!values.falls_back(GITHUB_URL));
    assert_eq!(values.effective(GITHUB_URL), None);
    assert!(matches!(
        Binding::of(&Source::Github, values),
        Err(BindingError::NoOrigin { key: "GITHUB_URL" })
    ));
    let requirements = GitHubConfig::binding().requirements;
    assert_eq!(
        ProviderConfig::resolve(values, requirements).missing_required_keys(requirements),
        vec!["GITHUB_URL"]
    );

    let calls = Arc::new(AtomicUsize::new(0));
    let runtime = ProviderRuntime::inspect(
        Arc::new(TestProvider {
            supported_os: &[SupportedOs::Windows, SupportedOs::Macos, SupportedOs::Linux],
            requirements,
            startup_result: ProviderCheckResult::available(),
            calls: Arc::clone(&calls),
        }),
        &connection,
        &Secrets::none(),
    )
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(runtime.info().problem, Some(ProviderProblem::NotConfigured));
    assert!(!runtime.usable());
}

/// Jira's URL has no default: unset, it is still a missing required key.
#[test]
fn an_unset_jira_url_is_still_missing() {
    use crate::provider::jira::JiraConfig;
    let requirements = JiraConfig::binding().requirements;
    let values =
        ConnectionValues::new([("JIRA_TOKEN".to_owned(), Some("jira-test".to_owned()))].into());
    let context = ProviderContext::resolve(&values, requirements);
    assert_eq!(
        context.missing_required_keys(requirements),
        vec!["JIRA_URL"]
    );
}
