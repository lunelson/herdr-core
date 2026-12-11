//! Why a terminal's program ended or is pending. On the wire and on disk it is
//! the snake_case word; in code it is this type, so a recovery decision cannot
//! hang on a misspelled string.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(from = "String", into = "String")]
#[schemars(with = "String")]
pub enum Reason {
    Exited,
    Killed,
    ServerStop,
    HostShutdown,
    /// A kept program died by signal without an exit code.
    Signaled,
    HolderLost,
    StoppedByRestart,
    /// The initial spawn timed out, but the holder may still be starting it.
    SpawnPending,
    /// `terminal.restart` ended the program and is starting it again.
    Restarting,
    /// A restart could not start it again.
    SpawnFailed,
    /// A word a registry from another build wrote.
    Other(String),
}

impl Reason {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Exited => "exited",
            Self::Killed => "killed",
            Self::ServerStop => "server_stop",
            Self::HostShutdown => "host_shutdown",
            Self::Signaled => "signaled",
            Self::HolderLost => "holder_lost",
            Self::StoppedByRestart => "stopped_by_restart",
            Self::SpawnPending => "spawn_pending",
            Self::Restarting => "restarting",
            Self::SpawnFailed => "spawn_failed",
            Self::Other(word) => word,
        }
    }
}

impl From<String> for Reason {
    fn from(word: String) -> Self {
        match word.as_str() {
            "exited" => Self::Exited,
            "killed" => Self::Killed,
            "server_stop" => Self::ServerStop,
            "host_shutdown" => Self::HostShutdown,
            "signaled" => Self::Signaled,
            "holder_lost" => Self::HolderLost,
            "stopped_by_restart" => Self::StoppedByRestart,
            "spawn_pending" => Self::SpawnPending,
            "restarting" => Self::Restarting,
            "spawn_failed" => Self::SpawnFailed,
            _ => Self::Other(word),
        }
    }
}

impl From<Reason> for String {
    fn from(reason: Reason) -> Self {
        reason.as_str().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_round_trips_and_an_unknown_one_survives() {
        for word in [
            "exited",
            "killed",
            "server_stop",
            "host_shutdown",
            "signaled",
            "holder_lost",
            "stopped_by_restart",
            "spawn_pending",
            "restarting",
            "spawn_failed",
            "from_a_newer_build",
        ] {
            let reason: Reason = serde_json::from_value(word.into()).unwrap();
            assert_eq!(matches!(reason, Reason::Other(_)), word == "from_a_newer_build", "{word}");
            assert_eq!(serde_json::to_value(&reason).unwrap(), word);
        }
    }
}
