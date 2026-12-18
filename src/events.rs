//! Events delivered from worker threads to the UI thread's \`poll\` hook.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use rune::AppHandle;

use crate::engine::{EngineCheck, ProbeResult};
use crate::engine_dist::EngineRelease;
use crate::gguf::ModelInfo;
use crate::hf::{HfFile, HfModel, RepoFit};
use crate::pc::PcSpecs;
use crate::state::AppState;

#[derive(Debug)]
pub enum Event {
    LogLine {
        run_id: u64,
        line: String,
    },
    ServerStarted {
        run_id: u64,
        pid: u32,
    },
    ServerExited {
        run_id: u64,
        code: Option<i32>,
        error: Option<String>,
        stopping: bool,
    },
    Probe {
        run_id: u64,
        result: ProbeResult,
    },
    EngineChecked(EngineCheck),
    EngineRelease {
        seq: u64,
        result: Result<EngineRelease, String>,
    },
    EngineInstallProgress {
        seq: u64,
        phase: String,
        downloaded: u64,
        total: u64,
        speed_bps: f64,
    },
    EngineInstallDone {
        seq: u64,
        tag: String,
        asset: String,
        path: PathBuf,
    },
    EngineInstallCancelled {
        seq: u64,
    },
    EngineInstallFailed {
        seq: u64,
        error: String,
    },
    ModelsScanned {
        seq: u64,
        models: Vec<ModelInfo>,
    },
    PickedModel {
        seq: u64,
        result: Result<ModelInfo, String>,
    },
    SearchDone {
        seq: u64,
        result: Result<Vec<HfModel>, String>,
    },
    FilesLoaded {
        seq: u64,
        repo: String,
        result: Result<Vec<HfFile>, String>,
    },
    PcSpecsDetected(PcSpecs),
    RepoSizesLoaded {
        seq: u64,
        repo: String,
        result: Result<Option<RepoFit>, String>,
    },
    DownloadProgress {
        id: String,
        downloaded: u64,
        total: u64,
        speed_bps: f64,
    },
    DownloadDone {
        id: String,
        path: PathBuf,
    },
    DownloadCancelled {
        id: String,
        downloaded: u64,
    },
    DownloadFailed {
        id: String,
        error: String,
    },
}

/// Cloneable bridge used by background workers: sends an event and wakes the Rune event loop
/// so \`poll\` drains the channel. Ordering is preserved by the FIFO channel.
#[derive(Clone)]
pub struct EventSender {
    tx: Sender<Event>,
    handle: AppHandle<AppState>,
}

impl EventSender {
    pub fn new(tx: Sender<Event>, handle: AppHandle<AppState>) -> Self {
        Self { tx, handle }
    }

    pub fn send(&self, event: Event) {
        if self.tx.send(event).is_ok() {
            self.handle.wake();
        }
    }
}
