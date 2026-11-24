#![forbid(unsafe_code)]
//! Short-lived `--worker` mode entrypoint for heavy one-off background tasks.

use deskr_core::brand::PRODUCT_NAME;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::PlatformError;
use thiserror::Error;

/// Errors raised by `--worker` task execution.
#[derive(Debug, Error)]
pub enum WorkerError {
    /// Missing or unknown job descriptor.
    #[error("unknown worker job: {0}")]
    UnknownJob(String),
    /// Platform error while executing job.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
}

/// Runs a short-lived `--worker` task stub.
pub fn run(job: Option<&str>) -> Result<(), WorkerError> {
    let job_name = job.unwrap_or("noop");
    if job_name.trim().is_empty() {
        return Err(WorkerError::UnknownJob(job_name.to_owned()));
    }
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        job = job_name,
        "initialized worker mode"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_rejects_empty_job_and_accepts_noop() {
        assert!(run(None).is_ok());
        assert!(matches!(run(Some("  ")), Err(WorkerError::UnknownJob(_))));
    }
}
