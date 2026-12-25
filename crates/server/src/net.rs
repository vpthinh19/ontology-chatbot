//! Máy khách HTTP dùng chung.

use reqwest::{Certificate, Client, ClientBuilder};

/// Chứng thư gốc nằm sẵn trong binary: không phụ thuộc ảnh nền, không đọc đĩa lúc khởi động.
pub fn client_builder() -> ClientBuilder {
    let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().filter_map(|der| Certificate::from_der(der).ok());
    Client::builder().tls_certs_only(roots).user_agent(concat!("ontchatbot/", env!("CARGO_PKG_VERSION")))
}
