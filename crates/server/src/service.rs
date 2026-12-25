//! Ráp các thành phần của dịch vụ từ cấu hình.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use assistant::llm::{ChatClient, Endpoint, Fallback, Provider};
use assistant::{Agent, Lookup};
use axum::http::HeaderMap;
use reqwest::Client;
use tokio_util::task::TaskTracker;

use crate::config::{Config, LlmConfig, StorageConfig};
use crate::events::oidc::OidcVerifier;
use crate::events::{EventBus, EventSink, PubSubTopic};
use crate::guard::{ChatGuard, LoginThrottle, TurnGate};
use crate::http::AdminSessions;
use crate::net;
use crate::storage::token::TokenSource;
use crate::storage::{
    AuditLog, ChatArchive, GcsLocation, GcsStore, LocalStore, ObjectStore, OntologyRepository, Revocations,
};

const GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com/v1beta/openai/";
/// Hạn của mỗi lần gọi API Google Cloud.
const CLOUD_TIMEOUT: Duration = Duration::from_secs(30);

pub type StartError = Box<dyn std::error::Error + Send + Sync>;

pub struct Service {
    pub config: Config,
    pub ontology: Arc<OntologyRepository>,
    pub agent: Agent,
    pub events: EventBus,
    /// Có khi nhận sự kiện từ Pub/Sub.
    pub push_verifier: Option<OidcVerifier>,
    pub guard: ChatGuard,
    pub gate: TurnGate,
    /// Có khi trang quản trị được bật.
    pub sessions: Option<AdminSessions>,
    pub logins: LoginThrottle,
    /// Các lượt đang chạy; tắt máy chủ thì chờ chúng ghi xong.
    pub tasks: TaskTracker,
}

/// Các kho đối tượng, mỗi loại dữ liệu một thư mục.
pub struct Stores {
    ontology: Arc<dyn ObjectStore>,
    ontology_file: String,
    chats: Arc<dyn ObjectStore>,
    audit: Arc<dyn ObjectStore>,
}

impl Service {
    pub async fn start(config: Config) -> Result<Arc<Self>, StartError> {
        let model = Arc::new(language_model(&config.llm)?);
        let tasks = TaskTracker::new();
        tasks.spawn({
            let model = model.clone();
            async move { model.preconnect().await }
        });

        let http = net::client_builder().timeout(CLOUD_TIMEOUT).build()?;
        let token = Arc::new(TokenSource::new(http.clone(), config.storage.gcs_access_token.get()));
        let stores = Stores::open(&config.storage, &http, &token)?;
        let ontology = Arc::new(stores.ontology_repository(&config.storage).await?);

        let chats = config.storage.chat_log.0.then(|| ChatArchive::new(stores.chats));
        let sink = EventSink { chats, audit: AuditLog::new(stores.audit.clone()) };
        let settings = &config.events;
        let topic = (!settings.topic.is_empty()).then(|| PubSubTopic::new(http.clone(), token, &settings.topic));
        let push_verifier = (!settings.audience.is_empty() && !settings.service_account.is_empty())
            .then(|| OidcVerifier::new(http, &settings.audience, &settings.service_account));
        let sessions = config.access.admin_token.get();
        let sessions = sessions.map(|token| AdminSessions::new(token, Revocations::new(stores.audit)));

        let lookup: Arc<dyn Lookup> = ontology.clone();
        Ok(Arc::new(Self {
            agent: Agent::new(model, lookup),
            ontology,
            events: EventBus::new(sink, topic),
            push_verifier,
            guard: ChatGuard::new(&config.limits),
            gate: TurnGate::new(config.limits.turn_slots, config.limits.turn_queue),
            sessions,
            logins: LoginThrottle::default(),
            tasks,
            config,
        }))
    }

    pub async fn has_admin_session(&self, headers: &HeaderMap) -> bool {
        match &self.sessions {
            Some(sessions) => sessions.is_open(headers).await,
            None => false,
        }
    }
}

impl Stores {
    pub fn open(config: &StorageConfig, http: &Client, token: &Arc<TokenSource>) -> Result<Self, StartError> {
        if config.gcs_uri.is_empty() {
            return Self::local(config);
        }
        let location = GcsLocation::parse(&config.gcs_uri)
            .ok_or_else(|| format!("địa chỉ Cloud Storage phải có dạng gs://bucket/…: {}", config.gcs_uri))?;
        let store = |folder: &str| -> Arc<dyn ObjectStore> {
            let prefix = format!("{}{folder}", location.folder);
            Arc::new(GcsStore::new(http.clone(), token.clone(), &location.bucket, &prefix))
        };
        Ok(Self {
            ontology: store(""),
            chats: store("chat-logs/"),
            audit: store("audit/"),
            ontology_file: location.file,
        })
    }

    fn local(config: &StorageConfig) -> Result<Self, StartError> {
        let file = config.ontology_path.file_name().and_then(|name| name.to_str());
        let folder = config.ontology_path.parent().unwrap_or(Path::new("."));
        Ok(Self {
            ontology: Arc::new(LocalStore::new(folder)),
            ontology_file: file.ok_or("đường dẫn ontology phải trỏ tới một tệp")?.to_owned(),
            chats: Arc::new(LocalStore::new(&config.chat_log_dir)),
            audit: Arc::new(LocalStore::new(config.chat_log_dir.with_file_name("audit"))),
        })
    }

    pub async fn ontology_repository(&self, config: &StorageConfig) -> Result<OntologyRepository, StartError> {
        let refresh_every = Duration::from_secs(config.refresh_seconds);
        let store = self.ontology.clone();
        Ok(OntologyRepository::open(store, &self.ontology_file, config.top_k, refresh_every).await?)
    }
}

/// Mô hình chính, các mô hình dự phòng cùng nhà cung cấp, rồi Gemini.
pub fn language_model(config: &LlmConfig) -> Result<Fallback, StartError> {
    let key = config.api_key.get().ok_or("chưa đặt ONTCHATBOT_LLM_API_KEY")?;
    let spares = config.fallback_models.iter().map(|model| model.trim());
    let models = std::iter::once(config.model.trim()).chain(spares.filter(|m| !m.is_empty() && *m != config.model));
    let mut endpoints: Vec<_> = models
        .map(|model| Endpoint {
            provider: Provider::Lightning,
            base_url: config.base_url.clone(),
            api_key: key.to_owned(),
            model: model.to_owned(),
        })
        .collect();
    endpoints.extend(config.gemini_api_key.get().map(|key| Endpoint {
        provider: Provider::Gemini,
        base_url: GEMINI_BASE_URL.to_owned(),
        api_key: key.to_owned(),
        model: config.gemini_model.clone(),
    }));
    let clients: Result<Vec<_>, _> =
        endpoints.into_iter().map(|endpoint| ChatClient::new(endpoint, net::client_builder())).collect();
    Ok(Fallback::new(clients?))
}
