//! Pure domain model for WBS Mail: no I/O, no runtime, only types and algorithms.

pub mod account;
pub mod message;
pub mod query;
pub mod thread;

pub use account::*;
pub use message::*;
pub use query::*;
pub use thread::*;
