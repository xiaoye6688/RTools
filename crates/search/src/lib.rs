//! Native application matching and a bounded, local-only file-name index.
//!
//! Reuse a [`SearchKey`] per application and a [`SearchQuery`] per keystroke.
//! The file index reads only directory entries and metadata, never file contents.

mod files;
mod filter;
mod matcher;
mod providers;

pub use providers::{External, everything_running};

pub use files::{FileIndex, allowed_folder, default_roots};
pub use matcher::{SearchKey, SearchQuery, score, usage_bonus};
