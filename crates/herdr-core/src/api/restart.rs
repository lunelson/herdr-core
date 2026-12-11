//! `terminal.restart`: end a program on purpose and start it again in place
//! from its OSC 7577 resume record. The terminal (address, parent, labels,
//! environment, children) stays; only its program is new.

use super::*;
use crate::platform::signal;

/// Hangup and terminate get time to save a transcript before kill.
const STOP: [(i32, u64); 3] = [(signal::HUP, 1000), (signal::TERM, 2000), (signal::KILL, 2000)];
/// How long the replacement may take: the recorded program's exit, then the spawn.
const START: Duration = Duration::from_secs(10);

/// Why `t` cannot be restarted now, if it can't. `busy`: the core is stopping or
/// restarting, or something else is already ending this program.
fn refusal(t: &Terminal, busy: bool) -> Option<RpcError> {
    let address = &t.address;
    if !t.is_live() {
        return Some(RpcError::new("finished", format!("{address} has finished"), "start it again with hc run"));
    }
    if busy || t.holder.is_none() || t.pid.is_none() {
        return Some(RpcError::new(
            "unavailable",
            format!("{address} is stopping, starting or being restarted"),
            "retry once it runs again",
        ));
    }
    if !t.resume.as_ref().is_some_and(crate::resume::Resume::has_record) {
        return Some(RpcError::new(
            "invalid_params",
            format!("{address} has no resume command (OSC 7577): restarting would lose its program"),
            format!("its program must report how to start it again; or end it with hc kill {address}"),
        ));
    }
    None
}

pub(super) async fn terminal_restart(core: Ctx<'_>, p: TerminalParams) -> Result<Public, RpcError> {
    let id = resolve(core, &p.terminal)?;
    {
        let mut st = core.lock();
        let busy = st.stopping
            || core.restart.load(std::sync::atomic::Ordering::SeqCst)
            || st.killing.contains(&id)
            || st.restarting.contains(&id);
        let Some(t) = st.reg.terminals.get(&id) else {
            return Err(RpcError::new("not_found", format!("{} was removed", p.terminal), "see `hc ls --all`"));
        };
        if let Some(refused) = refusal(t, busy) {
            return Err(refused);
        }
        st.restarting.insert(id);
    }
    let mut ended = false;
    for (signal, wait_ms) in STOP {
        if core.signal_until_gone(&[id], signal, wait_ms).await {
            ended = true;
            break;
        }
    }
    if !ended {
        core.lock().restarting.remove(&id);
        let address = crate::terminals::address(id);
        return Err(RpcError::new("unavailable", format!("{address} did not end"), "check it with hc get"));
    }
    // Start it now rather than on the next recovery tick.
    let started =
        |st: &crate::runtime::State| st.reg.terminals.get(&id).is_none_or(|t| !t.is_live() || t.pid.is_some());
    let deadline = tokio::time::Instant::now() + START;
    while tokio::time::Instant::now() < deadline {
        core.core.clone().recover_kept(false).await;
        if core.wait_for(Duration::from_millis(100), started).await {
            break;
        }
    }
    core.saw(p.caller.as_deref(), id);
    let t = record(core, id)?;
    core.flush_saved().await?;
    match t.reason.as_deref() {
        Some("spawn_failed") => Err(RpcError::new(
            "spawn_failed",
            format!("{} ended and could not start again", t.address),
            "see its screen with hc read",
        )),
        _ => Ok(Public(t)),
    }
}
