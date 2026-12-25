//! `ontchatbot serve | ask | search`.

mod clock;
mod config;
mod events;
mod guard;
mod http;
mod net;
mod service;
mod storage;

use std::io::Write;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use assistant::llm::Message;
use assistant::{Agent, AgentEvent, Lookup};
use clap::{Parser, Subcommand};
use futures::StreamExt;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

use config::{Config, LlmConfig, StorageConfig};
use service::{Service, StartError, Stores};
use storage::token::TokenSource;

/// Cloud Run cho 10 giây từ SIGTERM tới khi tắt hẳn.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(8);

#[derive(Parser)]
#[command(version, about = "Chatbot học vụ Trường Đại học Nha Trang")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Chạy dịch vụ HTTP.
    Serve {
        #[arg(long, default_value = "127.0.0.1", env = "ONTCHATBOT_HOST")]
        host: IpAddr,
        #[arg(long, default_value_t = 8000, env = "PORT")]
        port: u16,
        #[command(flatten)]
        config: Box<Config>,
    },
    /// Hỏi một câu và in câu trả lời.
    Ask {
        question: String,
        #[command(flatten)]
        llm: LlmConfig,
        #[command(flatten)]
        storage: StorageConfig,
    },
    /// Tra từ khoá và in kết quả mà mô hình nhận được.
    Search {
        #[arg(required = true)]
        keywords: Vec<String>,
        #[command(flatten)]
        storage: StorageConfig,
    },
}

#[tokio::main]
async fn main() -> Result<(), StartError> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).with_ansi(false).init();
    match Cli::parse().command {
        Command::Serve { host, port, config } => serve(SocketAddr::new(host, port), *config).await,
        Command::Ask { question, llm, storage } => ask(question, &llm, &storage).await,
        Command::Search { keywords, storage } => {
            println!("{}", open_ontology(&storage).await?.lookup(&keywords));
            Ok(())
        }
    }
}

async fn serve(address: SocketAddr, config: Config) -> Result<(), StartError> {
    let started = Instant::now();
    if config.access.backend_token.get().is_none() {
        return Err("chưa đặt ONTCHATBOT_BACKEND_TOKEN".into());
    }
    let service = Service::start(config).await?;
    let listener = TcpListener::bind(address).await?;
    tracing::info!(%address, ms = started.elapsed().as_millis(), "sẵn sàng");
    let tasks = service.tasks.clone();
    axum::serve(listener, http::router(service)).with_graceful_shutdown(terminated()).await?;
    tasks.close();
    let _ = tokio::time::timeout(SHUTDOWN_GRACE, tasks.wait()).await;
    Ok(())
}

async fn terminated() {
    let mut terminate = signal(SignalKind::terminate()).expect("đăng ký được SIGTERM");
    let mut interrupt = signal(SignalKind::interrupt()).expect("đăng ký được SIGINT");
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }
}

async fn ask(question: String, llm: &LlmConfig, storage: &StorageConfig) -> Result<(), StartError> {
    let ontology = Arc::new(open_ontology(storage).await?);
    let agent = Agent::new(Arc::new(service::language_model(llm)?), ontology.clone());
    let snapshot = ontology.snapshot();
    let mut events = std::pin::pin!(agent.stream(&snapshot.system_prompt, vec![Message::User { content: question }]));
    while let Some(event) = events.next().await {
        match event? {
            AgentEvent::TextDelta(text) => {
                print!("{text}");
                std::io::stdout().flush()?;
            }
            AgentEvent::LookupStarted(keywords) => eprintln!("[tra cứu: {}]", keywords.join(" · ")),
            AgentEvent::LookupFinished(_) => {}
            AgentEvent::Completed { .. } => println!(),
        }
    }
    Ok(())
}

async fn open_ontology(storage: &StorageConfig) -> Result<storage::OntologyRepository, StartError> {
    let http = net::client_builder().build()?;
    let token = Arc::new(TokenSource::new(http.clone(), storage.gcs_access_token.get()));
    Stores::open(storage, &http, &token)?.ontology_repository(storage).await
}
