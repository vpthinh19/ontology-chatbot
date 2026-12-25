//! Cấu hình đọc từ biến môi trường hoặc dòng lệnh, chia theo nơi dùng.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use clap::Args;

#[derive(Clone, Debug, Args)]
pub struct Config {
    #[command(flatten)]
    pub llm: LlmConfig,
    #[command(flatten)]
    pub storage: StorageConfig,
    #[command(flatten)]
    pub access: AccessConfig,
    #[command(flatten)]
    pub limits: LimitConfig,
    #[command(flatten)]
    pub events: EventConfig,
}

#[derive(Clone, Debug, Args)]
pub struct LlmConfig {
    /// Mô hình chính.
    #[arg(long = "llm", env = "ONTCHATBOT_LLM_MODEL", default_value = "lightning-ai/gemma-4-31B-it")]
    pub model: String,
    #[arg(long, env = "ONTCHATBOT_LLM_BASE_URL", default_value = "https://lightning.ai/api/v1/")]
    pub base_url: String,
    #[arg(long, env = "ONTCHATBOT_LLM_API_KEY", default_value = "", hide_env_values = true)]
    pub api_key: Secret,
    /// Mô hình dự phòng cùng nhà cung cấp, ngăn bằng dấu phẩy.
    #[arg(long, env = "ONTCHATBOT_LLM_FALLBACK_MODELS", default_value = "", value_delimiter = ',')]
    pub fallback_models: Vec<String>,
    /// Có khoá thì Google AI Studio là nấc dự phòng cuối.
    #[arg(long, env = "ONTCHATBOT_LLM_API_KEY_GEMINI", default_value = "", hide_env_values = true)]
    pub gemini_api_key: Secret,
    #[arg(long, env = "ONTCHATBOT_LLM_MODEL_GEMINI", default_value = "gemini-3.5-flash-lite")]
    pub gemini_model: String,
}

#[derive(Clone, Debug, Args)]
pub struct StorageConfig {
    /// `gs://bucket[/thư-mục][/ontology.trig]`; shapes.ttl và lịch sử nằm cùng thư mục.
    #[arg(long, env = "ONTCHATBOT_ONTOLOGY_GCS_URI", default_value = "")]
    pub gcs_uri: String,
    /// Khoá Cloud Storage khi chạy ngoài Google Cloud.
    #[arg(long, env = "ONTCHATBOT_GCS_ACCESS_TOKEN", default_value = "", hide_env_values = true)]
    pub gcs_access_token: Secret,
    /// Tệp ontology khi không dùng Cloud Storage; shapes.ttl nằm cạnh nó.
    #[arg(long = "ontology", env = "ONTCHATBOT_ONTOLOGY_PATH", default_value = "resources/ontology/ontology.trig")]
    pub ontology_path: PathBuf,
    /// Thư mục lịch sử chat và nhật ký quản trị khi không dùng Cloud Storage.
    #[arg(long, env = "ONTCHATBOT_CHATLOG_DIR", default_value = "logs/chat")]
    pub chat_log_dir: PathBuf,
    /// `off` để không lưu lịch sử chat.
    #[arg(long, env = "ONTCHATBOT_CHATLOG", default_value = "on")]
    pub chat_log: Switch,
    /// Giữa hai lần hỏi Cloud Storage xem có bản mới, tính bằng giây.
    #[arg(long, env = "ONTCHATBOT_ONTOLOGY_REFRESH_SECONDS", default_value_t = 60)]
    pub refresh_seconds: u64,
    #[arg(long, env = "ONTCHATBOT_SEARCH_TOP_K", default_value_t = 5)]
    pub top_k: usize,
}

#[derive(Clone, Debug, Args)]
pub struct AccessConfig {
    /// Khoá mà webui dùng để gọi dịch vụ.
    #[arg(long, env = "ONTCHATBOT_BACKEND_TOKEN", default_value = "", hide_env_values = true)]
    pub backend_token: Secret,
    /// Mật khẩu quản trị; để trống thì không có trang quản trị.
    #[arg(long, env = "ONTCHATBOT_ADMIN_TOKEN", default_value = "", hide_env_values = true)]
    pub admin_token: Secret,
    #[arg(long, env = "ONTCHATBOT_CORS_ORIGINS", default_value = "", value_delimiter = ',')]
    pub cors_origins: Vec<String>,
}

#[derive(Clone, Debug, Args)]
pub struct LimitConfig {
    /// Số lượt trả lời chạy cùng lúc.
    #[arg(long, env = "ONTCHATBOT_TURN_SLOTS", default_value_t = 4)]
    pub turn_slots: usize,
    /// Số lượt được xếp hàng chờ.
    #[arg(long, env = "ONTCHATBOT_TURN_QUEUE", default_value_t = 8)]
    pub turn_queue: usize,
    /// Số câu mỗi phút của một phiên chat.
    #[arg(long, env = "ONTCHATBOT_RATE_SESSION", default_value_t = 10)]
    pub per_session: u32,
    /// Số câu mỗi phút của một địa chỉ IP; rộng vì cả trường có thể đi chung một IP.
    #[arg(long, env = "ONTCHATBOT_RATE_IP", default_value_t = 60)]
    pub per_ip: u32,
    /// Số lượt mỗi ngày của một bản dịch vụ, để chặn chi phí mô hình khi bị dội câu hỏi.
    #[arg(long, env = "ONTCHATBOT_DAILY_TURNS", default_value_t = 5000)]
    pub daily_turns: u32,
}

#[derive(Clone, Debug, Args)]
pub struct EventConfig {
    /// `projects/<dự án>/topics/<chủ đề>`; để trống thì ghi thẳng, không qua Pub/Sub.
    #[arg(long, env = "ONTCHATBOT_PUBSUB_TOPIC", default_value = "")]
    pub topic: String,
    /// Địa chỉ nhận mà Pub/Sub ghi trong chữ ký OIDC.
    #[arg(long, env = "ONTCHATBOT_PUBSUB_AUDIENCE", default_value = "")]
    pub audience: String,
    /// Tài khoản dịch vụ mà Pub/Sub dùng để ký.
    #[arg(long, env = "ONTCHATBOT_PUBSUB_SERVICE_ACCOUNT", default_value = "")]
    pub service_account: String,
}

/// Giá trị không bao giờ được in ra.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// `None` khi để trống.
    pub fn get(&self) -> Option<&str> {
        (!self.0.is_empty()).then_some(self.0.as_str())
    }
}

impl From<&str> for Secret {
    fn from(text: &str) -> Self {
        Self(text.trim().to_owned())
    }
}

impl FromStr for Secret {
    type Err = std::convert::Infallible;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Ok(text.into())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_empty() { "<trống>" } else { "<ẩn>" })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch(pub bool);

impl FromStr for Switch {
    type Err = std::convert::Infallible;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Ok(Self(!["off", "0", "false", "no"].contains(&text.trim().to_lowercase().as_str())))
    }
}
