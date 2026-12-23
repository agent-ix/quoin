// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! The signals that end a session.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ix_trace_rs::implements;
use signal_hook::{SigId, consts, flag, low_level};

#[cfg(unix)]
const ENDING: [i32; 3] = [consts::SIGINT, consts::SIGTERM, consts::SIGHUP];
#[cfg(not(unix))]
const ENDING: [i32; 2] = [consts::SIGINT, consts::SIGTERM];

/// Counts the signals that ask for the end.
pub(super) struct Signals {
    arrived: Arc<AtomicBool>,
    seen: u8,
    handlers: Vec<SigId>,
}

impl Signals {
    /// Begin to listen, so that no signal ends the process without a record.
    pub(super) fn listen() -> Result<Self, String> {
        let mut signals = Self {
            arrived: Arc::new(AtomicBool::new(false)),
            seen: 0,
            handlers: Vec::new(),
        };
        for signal in ENDING {
            let handler = flag::register(signal, Arc::clone(&signals.arrived))
                .map_err(|error| format!("cannot listen for signals: {error}"))?;
            signals.handlers.push(handler);
        }
        Ok(signals)
    }

    /// The first signal: read no further.
    pub(super) fn stops_reading(&mut self) -> bool {
        self.look();
        self.seen >= 1
    }

    /// The second signal: run no monitor any more.
    #[implements("FR-280-AC-12")]
    pub(super) fn stops_monitor(&mut self) -> bool {
        self.look();
        self.seen >= 2
    }

    fn look(&mut self) {
        if self.arrived.swap(false, Ordering::SeqCst) {
            self.seen = self.seen.saturating_add(1);
        }
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for handler in self.handlers.drain(..) {
            low_level::unregister(handler);
        }
    }
}
