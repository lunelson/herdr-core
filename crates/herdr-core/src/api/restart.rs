//! `terminal.restart`: end a program on purpose and start it again in place
//! from its OSC 7577 resume record. The terminal (address, parent, labels,
//! environment, children) stays; only its program is new.

use super::*;
use crate::reason::Reason;

/// How long the replacement may take: the recorded program's exit, then the spawn (on the next recovery tick).
const START: Duration = Duration::from_secs(10);

/// Why `t` cannot be restarted now, if it can't. `busy`: the core, or something
/// else, is already ending this program.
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
        let busy = core.ending(&st, id);
        let Some(t) = st.reg.terminals.get(&id) else {
            return Err(RpcError::new("not_found", format!("{} was removed", p.terminal), "see `hc ls --all`"));
        };
        if let Some(refused) = refusal(t, busy) {
            return Err(refused);
        }
        st.restarting.insert(id);
    }
    if !core.stop(&[id]).await {
        core.lock().restarting.remove(&id);
        let address = crate::terminals::address(id);
        return Err(RpcError::new("unavailable", format!("{address} did not end"), "check it with hc get"));
    }
    // Recovery starts it again on its next tick.
    let started =
        |st: &crate::runtime::State| st.reg.terminals.get(&id).is_none_or(|t| !t.is_live() || t.pid.is_some());
    core.wait_for(START, started).await;
    core.saw(p.caller.as_deref(), id);
    let t = record(core, id)?;
    core.flush_saved().await?;
    match not_started(&t) {
        Some(error) => Err(error),
        None => Ok(Public(t)),
    }
}

/// Why the replacement is not running, judged by the terminal's state.
fn not_started(t: &Terminal) -> Option<RpcError> {
    if t.reason == Some(Reason::SpawnFailed) {
        return Some(RpcError::new(
            "spawn_failed",
            format!("{} ended and could not start again", t.address),
            "see its screen with hc read",
        ));
    }
    (t.is_live() && t.pid.is_none()).then(|| {
        RpcError::new(
            "unavailable",
            format!("{} ended and is still starting again", t.address),
            "it starts on its own; check it with hc get",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replacement_that_is_not_running_is_an_error_whatever_the_reason() {
        let mut reg = crate::terminals::Registry::default();
        let id =
            reg.create(crate::terminals::NewTerminal { argv: vec!["sh".into()], ..Default::default() }, 0).unwrap();
        let t = reg.terminals.get_mut(&id).unwrap();
        t.pid = Some(7);
        assert!(not_started(t).is_none());
        t.pid = None;
        t.reason = Some(Reason::Restarting);
        assert_eq!(not_started(t).unwrap().kind, "unavailable", "still waiting on its start");
        t.reason = Some(Reason::SpawnFailed);
        assert_eq!(not_started(t).unwrap().kind, "spawn_failed");
    }
}
