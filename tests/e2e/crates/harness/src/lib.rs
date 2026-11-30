#![forbid(unsafe_code)]
//! Shared opaque-box E2E test harness for `deskr`.
//!
//! Provides test case definitions, isolated portable sandboxes, binary discovery
//! and phase-capability gating, opaque-box probe helpers, live named-pipe IPC
//! sessions, fixture loading, and deterministic JSON/text run reporting.

pub mod fixtures;
pub mod ipc_live;
pub mod ipc_wire;
pub mod probes;
pub mod registry;
pub mod report;
pub mod sandbox;
pub mod target;
pub mod types;

pub use fixtures::FixtureStore;
pub use ipc_live::{
    HostChildGuard, LiveHostSession, LivePipeClient, current_user_pipe_name, current_user_sid,
    wait_for_pipe_clear,
};
pub use ipc_wire::{
    LiveEnvelope, MAX_FRAME_BYTES, PROTOCOL_VERSION, read_envelope, write_envelope, write_raw_bytes,
};
pub use probes::{CliOutput, ProbeRunner};
pub use registry::SuiteRegistry;
pub use report::{CaseReport, FeatureSummary, RunFilter, RunReport, execute_suite};
pub use sandbox::SandboxEnv;
pub use target::DeskrTarget;
pub use types::{
    FeatureId, HarnessError, PhaseTarget, ProbeMode, TestCase, TestContext, TestFn, TestOutcome,
    Tier,
};

#[cfg(test)]
mod tests;
