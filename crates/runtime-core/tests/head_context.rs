use builder::{AssemblyCandidate, AssemblyCandidateKind, SimulationApproval};
use parking_lot::RwLock;
use runtime_core::{
    RuntimeCore, RuntimeCoreConfig, RuntimeCoreDeps, RuntimeCoreStartArgs, RuntimeIngestMode,
};
use scheduler::{SchedulerConfig, spawn_scheduler_with_rehydration};
use std::sync::Arc;
use storage::{InMemoryStorage, StorageWriteHandle, StorageWriteOp};
use tokio::sync::mpsc;

#[tokio::test]
async fn new_head_updates_runtime_context_and_invalidates_stale_builder_state() {
    let handle = test_runtime_core();

    handle.observe_head(101, [1; 32]).await.unwrap();
    handle.with_builder_engine_mut(|engine| {
        let _ = engine.insert(AssemblyCandidate {
            candidate_id: "cand-head-test".to_owned(),
            tx_hashes: vec![[0x11; 32]],
            priority_score: 1,
            gas_used: 21_000,
            kind: AssemblyCandidateKind::Transaction,
            simulation: SimulationApproval {
                sim_id: "sim-head-test".to_owned(),
                block_number: 101,
                approved: true,
            },
        });
    });
    assert_eq!(handle.builder_snapshot().candidates.len(), 1);

    handle.observe_head(102, [2; 32]).await.unwrap();

    let snapshot = handle.current_block_context();
    assert_eq!(snapshot.block_number, 102);
    assert!(snapshot.parent_hash.is_some());
    assert_eq!(handle.builder_snapshot().candidates.len(), 0);
}

fn test_runtime_core() -> runtime_core::RuntimeCoreHandle {
    let scheduler = spawn_scheduler_with_rehydration(SchedulerConfig::default(), None, Vec::new())
        .expect("valid scheduler runtime");
    let (storage_tx, _storage_rx) = mpsc::channel::<StorageWriteOp>(8);
    RuntimeCore::start(RuntimeCoreStartArgs {
        deps: RuntimeCoreDeps {
            storage: Arc::new(RwLock::new(InMemoryStorage::default())),
            writer: StorageWriteHandle::from_sender(storage_tx),
            scheduler,
        },
        config: RuntimeCoreConfig {
            ingest_mode: RuntimeIngestMode::Rpc,
            rebuild_scheduler_from_rpc: false,
        },
    })
    .expect("runtime core should start")
}
