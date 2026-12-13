//! Background glTF import jobs.
//!
//! Parsing/flattening a large model used to freeze the editor. Imports now
//! run on a worker thread with progress and cancellation, including the
//! distance-LOD decimation; the finished mesh is applied on the main thread
//! (asset registration, GPU upload, camera focus) by
//! [`App::poll_import_jobs`].

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Debug, Default)]
pub(crate) struct ImportProgressState {
    pub(crate) phase: String,
    pub(crate) done: usize,
    pub(crate) total: usize,
    pub(crate) cancelled: bool,
}

type FinishedImport = (
    u64,
    PathBuf,
    Instant,
    Result<nex_engine::gltf_import::ImportedMesh, String>,
    bool,
);

pub(crate) struct ImportJob {
    pub(crate) id: u64,
    pub(crate) path: PathBuf,
    pub(crate) started: Instant,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) progress: Arc<Mutex<ImportProgressState>>,
    receiver: std::sync::mpsc::Receiver<Result<nex_engine::gltf_import::ImportedMesh, String>>,
}

impl ImportJob {
    pub(crate) fn fraction(&self) -> Option<f32> {
        let progress = self.progress.lock().unwrap();
        (progress.total > 0).then(|| (progress.done as f32 / progress.total as f32).clamp(0.0, 1.0))
    }
}

impl App {
    /// Queue a glTF/GLB import on a background thread.
    pub(crate) fn start_import_gltf(&mut self, path: PathBuf) {
        if self.import_jobs.iter().any(|j| j.path == path) {
            self.log(Level::Warn, format!("Already importing {}", path.display()));
            return;
        }
        let id = self.next_import_id;
        self.next_import_id += 1;
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Mutex::new(ImportProgressState {
            phase: "queued".to_string(),
            ..Default::default()
        }));
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_cancel = cancel.clone();
        let worker_progress = progress.clone();
        let worker_path = path.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("gltf-import-{id}"))
            .spawn(move || {
                let result = nex_engine::gltf_import::load_chain_with_progress(
                    &worker_path,
                    &worker_cancel,
                    &|p| {
                        let mut state = worker_progress.lock().unwrap();
                        state.phase = p.phase.to_string();
                        state.done = p.done;
                        state.total = p.total;
                    },
                )
                .map_err(|e| e.to_string());
                let _ = sender.send(result);
            });
        match spawned {
            Ok(_) => {
                self.import_jobs.push(ImportJob {
                    id,
                    path: path.clone(),
                    started: Instant::now(),
                    cancel,
                    progress,
                    receiver,
                });
                self.log(
                    Level::Info,
                    format!("Importing {} in background…", path.display()),
                );
            }
            Err(e) => {
                self.log(
                    Level::Error,
                    format!("Could not start import worker for {}: {e}", path.display()),
                );
            }
        }
    }

    pub(crate) fn cancel_import_job(&mut self, id: u64) {
        if let Some(job) = self.import_jobs.iter().find(|j| j.id == id) {
            job.cancel.store(true, Ordering::Relaxed);
            job.progress.lock().unwrap().cancelled = true;
            self.log(
                Level::Warn,
                format!("Cancelling import of {}", job.path.display()),
            );
        }
    }

    /// Drain finished workers and apply their results on the main thread.
    pub(crate) fn poll_import_jobs(&mut self) {
        if self.import_jobs.is_empty() {
            return;
        }
        let mut finished: Vec<FinishedImport> = Vec::new();
        for job in &self.import_jobs {
            match job.receiver.try_recv() {
                Ok(result) => {
                    let cancelled = job.progress.lock().unwrap().cancelled;
                    finished.push((job.id, job.path.clone(), job.started, result, cancelled));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    finished.push((
                        job.id,
                        job.path.clone(),
                        job.started,
                        Err("import worker exited unexpectedly".to_string()),
                        false,
                    ));
                }
            }
        }
        if finished.is_empty() {
            return;
        }
        self.import_jobs
            .retain(|job| !finished.iter().any(|(id, ..)| *id == job.id));
        for (_, path, started, result, cancelled) in finished {
            match result {
                Ok(imported) if !cancelled => self.apply_imported_levels(
                    path,
                    imported.data,
                    imported.levels,
                    started.elapsed().as_secs_f64(),
                ),
                Ok(_) => self.log(Level::Warn, format!("Import cancelled: {}", path.display())),
                Err(error) => {
                    if cancelled || error.contains("cancelled") {
                        self.log(Level::Warn, format!("Import cancelled: {}", path.display()));
                    } else {
                        self.log(
                            Level::Error,
                            format!("Import failed for {}: {error}", path.display()),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_fraction_and_cancel_flag() {
        let (_sender, receiver) = std::sync::mpsc::channel();
        let job = ImportJob {
            id: 1,
            path: PathBuf::from("model.gltf"),
            started: Instant::now(),
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Mutex::new(ImportProgressState {
                phase: "building".to_string(),
                done: 1,
                total: 4,
                cancelled: false,
            })),
            receiver,
        };
        assert_eq!(job.fraction(), Some(0.25));
        job.cancel.store(true, Ordering::Relaxed);
        assert!(job.cancel.load(Ordering::Relaxed));
    }
}
