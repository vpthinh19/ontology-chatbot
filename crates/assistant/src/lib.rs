//! Trợ lý học vụ: LLM viết câu trả lời, dữ kiện chỉ lấy qua công cụ tra cứu.

mod agent;
pub mod llm;
mod marks;
mod prompt;
mod tool;

pub use agent::{Agent, AgentError, AgentEvent, MAX_STEPS};
pub use marks::Mark;
pub use prompt::system_prompt;
pub use tool::{Lookup, answer as lookup};
