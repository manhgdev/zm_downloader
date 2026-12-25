//! Network-facing engine: outbound policy, provider API, native extractors,
//! HLS / track download, discovery and the transfer pipeline. It knows nothing
//! about the UI.
pub mod archive;
pub mod auth;
pub mod discovery;
pub mod fast;
pub mod hls;
pub mod integration;
pub mod media;
pub mod native;
pub mod net;
#[cfg(test)]
pub mod sample;
pub mod title;
pub mod tracks;
pub mod transfer;
pub mod webpage;
