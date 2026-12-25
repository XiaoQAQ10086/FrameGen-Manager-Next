use std::ops::Deref;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use fgm_infra::deployment::DeploymentProgress;
use serde_json::{Value, json};

/// Current long-running operation, shared with the UI through the FFI.
pub(crate) struct OperationState {
    pub(crate) kind: String,
    pub(crate) cancelled: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
    found: AtomicUsize,
    phase: Mutex<String>,
}

/// RAII guard that automatically pops `OperationState` from `REGISTRY` on drop
/// so a panic inside a command can never leave `operation.progress` stuck active.
pub(crate) struct OperationGuard(Arc<OperationState>);

impl Deref for OperationGuard {
    type Target = OperationState;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl AsRef<OperationState> for OperationGuard {
    fn as_ref(&self) -> &OperationState {
        &self.0
    }
}

impl Drop for OperationGuard {
    fn drop(&mut self) {
        remove_op(&self.0);
    }
}

impl DeploymentProgress for OperationState {
    fn start(&self, total: usize) {
        self.total.store(total, Ordering::Relaxed);
        self.done.store(0, Ordering::Relaxed);
    }

    fn advance(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
    }
}

struct Registry {
    stack: Mutex<Vec<Arc<OperationState>>>,
}

static REGISTRY: LazyLock<Registry> = LazyLock::new(|| Registry {
    stack: Mutex::new(Vec::new()),
});

pub(crate) fn begin(kind: &str) -> OperationGuard {
    let state = Arc::new(OperationState {
        kind: kind.to_string(),
        cancelled: AtomicBool::new(false),
        done: AtomicUsize::new(0),
        total: AtomicUsize::new(0),
        found: AtomicUsize::new(0),
        phase: Mutex::new(String::new()),
    });
    if let Ok(mut stack) = REGISTRY.stack.lock() {
        stack.push(state.clone());
    }
    OperationGuard(state)
}

fn remove_op(target: &Arc<OperationState>) {
    if let Ok(mut stack) = REGISTRY.stack.lock()
        && let Some(pos) = stack.iter().rposition(|entry| Arc::ptr_eq(entry, target))
    {
        stack.remove(pos);
    }
}

pub(crate) fn finish_op(target: &OperationGuard) {
    remove_op(&target.0);
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn finish() {
    if let Ok(mut stack) = REGISTRY.stack.lock() {
        let _ = stack.pop();
    }
}

pub(crate) fn report_bytes(state: &OperationState, done: u64) {
    state.done.store(done as usize, Ordering::Relaxed);
}

pub(crate) fn report_total(state: &OperationState, total: u64) {
    state.total.store(total as usize, Ordering::Relaxed);
}

/// Publishes the library-scan phase, completed source count and games found.
pub(crate) fn report_scan(state: &OperationState, phase: &str, completed: usize, found: usize) {
    if let Ok(mut current) = state.phase.lock() {
        current.clear();
        current.push_str(phase);
    }
    state.done.store(completed, Ordering::Relaxed);
    state.found.store(found, Ordering::Relaxed);
}

/// Returns `{"active":true,"kind":"deploy","done":3,"total":8,"cancelled":false}`.
pub(crate) fn progress() -> Value {
    let current = REGISTRY
        .stack
        .lock()
        .ok()
        .and_then(|stack| stack.last().cloned());
    match current {
        Some(state) => json!({
            "ok": true,
            "active": true,
            "kind": state.kind,
            "done": state.done.load(Ordering::Relaxed),
            "total": state.total.load(Ordering::Relaxed),
            "found": state.found.load(Ordering::Relaxed),
            "phase": state.phase.lock().map(|phase| phase.clone()).unwrap_or_default(),
            "cancelled": state.cancelled.load(Ordering::Relaxed),
        }),
        None => json!({
            "ok": true,
            "active": false,
            "done": 0,
            "total": 0,
            "found": 0,
            "phase": "",
            "cancelled": false,
        }),
    }
}

/// Requests cancellation of all active operations on the stack so concurrent
/// checks (such as packs.check + anr.checkOnline) cancel together cleanly.
pub(crate) fn cancel() -> Value {
    let active: Vec<Arc<OperationState>> = REGISTRY
        .stack
        .lock()
        .map(|stack| stack.clone())
        .unwrap_or_default();
    if active.is_empty() {
        return json!({ "ok": false, "code": "NoActiveOperation" });
    }
    for state in active {
        state.cancelled.store(true, Ordering::Relaxed);
    }
    json!({ "ok": true, "cancelled": true })
}
