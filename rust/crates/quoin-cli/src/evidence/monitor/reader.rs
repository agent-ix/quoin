// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Agent-IX

//! Lines from an endless or hostile input, without holding a long one.

use std::io::{ErrorKind, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel};
use std::thread;
use std::time::Duration;

use ix_trace_rs::implements;

/// The lines that wait for the monitor. When there are more, the source waits.
const HELD: usize = 64;
/// The bytes taken from the input at once.
const CHUNK: usize = 16 * 1024;

/// What came from the input.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Received {
    /// A line without its line break.
    Line(Vec<u8>),
    /// A line over the limit, of which nothing was kept.
    TooLong,
    /// The input broke off with a read error. Nothing follows.
    Broken,
}

/// Cuts bytes into lines.
struct Cutter {
    pending: Vec<u8>,
    is_too_long: bool,
    limit: usize,
}

impl Cutter {
    const fn new(limit: usize) -> Self {
        Self {
            pending: Vec::new(),
            is_too_long: false,
            limit,
        }
    }

    /// Take the next bytes and hand over each line they end. `false` when
    /// nobody takes lines any more.
    #[implements("FR-280-AC-10")]
    fn push(&mut self, bytes: &[u8], emit: &mut dyn FnMut(Received) -> bool) -> bool {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            let ended = part.strip_suffix(b"\n");
            self.keep(ended.unwrap_or(part));
            if ended.is_some() && !emit(self.take()) {
                return false;
            }
        }
        true
    }

    fn keep(&mut self, bytes: &[u8]) {
        if self.pending.len() + bytes.len() > self.limit {
            self.is_too_long = true;
            self.pending = Vec::new();
        }
        if !self.is_too_long {
            self.pending.extend_from_slice(bytes);
        }
    }

    fn take(&mut self) -> Received {
        let line = std::mem::take(&mut self.pending);
        if std::mem::take(&mut self.is_too_long) {
            Received::TooLong
        } else {
            Received::Line(line)
        }
    }

    /// The last line, when no line break ended it.
    fn end(&mut self) -> Option<Received> {
        (self.is_too_long || !self.pending.is_empty()).then(|| self.take())
    }
}

/// What a wait for a line led to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// Something came.
    Received(Received),
    /// Nothing came in that time.
    Nothing,
    /// The input is at its end.
    End,
}

/// Reads an input in its own thread, so that a silent source blocks nothing.
pub(super) struct Reader {
    lines: Receiver<Received>,
    stop: Arc<AtomicBool>,
    /// The thread waits for the input and holds no line.
    is_waiting: Arc<AtomicBool>,
}

impl Reader {
    /// Begin to read `input`, whose lines may have `line_limit` bytes.
    pub(super) fn start(mut input: Box<dyn Read + Send>, line_limit: usize) -> Self {
        let (sender, lines) = sync_channel(HELD);
        let reader = Self {
            lines,
            stop: Arc::new(AtomicBool::new(false)),
            is_waiting: Arc::new(AtomicBool::new(false)),
        };
        let stop = Arc::clone(&reader.stop);
        let is_waiting = Arc::clone(&reader.is_waiting);
        // Never joined: it can wait for a source that stays silent for ever.
        thread::spawn(move || {
            let mut emit = |received| sender.send(received).is_ok();
            let mut cutter = Cutter::new(line_limit);
            let mut chunk = vec![0; CHUNK];
            while !stop.load(Ordering::SeqCst) {
                is_waiting.store(true, Ordering::SeqCst);
                let read = input.read(&mut chunk);
                is_waiting.store(false, Ordering::SeqCst);
                match read {
                    Ok(0) => {
                        if let Some(last) = cutter.end() {
                            emit(last);
                        }
                        return;
                    }
                    Ok(length) => {
                        let bytes = chunk.get(..length).unwrap_or_default();
                        if !cutter.push(bytes, &mut emit) {
                            return;
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::Interrupted => {}
                    Err(_) => {
                        emit(Received::Broken);
                        return;
                    }
                }
            }
        });
        reader
    }

    /// Wait for a line.
    pub(super) fn next(&self, wait: Duration) -> Next {
        match self.lines.recv_timeout(wait) {
            Ok(received) => Next::Received(received),
            Err(RecvTimeoutError::Timeout) => Next::Nothing,
            Err(RecvTimeoutError::Disconnected) => Next::End,
        }
    }

    /// Whether another line follows. Only for an input that ends.
    pub(super) fn goes_on(&self) -> bool {
        self.lines.recv().is_ok()
    }

    /// Read nothing more. What was read before is still in [`Self::rest`]; the
    /// beginning of a line that has not ended is dropped.
    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// After [`Self::stop`], the next line that was read before it.
    #[implements("FR-280-AC-12")]
    pub(super) fn rest(&self) -> Option<Received> {
        loop {
            match self.lines.try_recv() {
                Ok(received) => return Some(received),
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {}
            }
            if self.is_waiting.load(Ordering::SeqCst) {
                // It may have handed a line over between the two looks.
                return self.lines.try_recv().ok();
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, reason = "test assertions may panic")]
mod tests {
    use std::io::{Cursor, Read};
    use std::time::Duration;

    use ix_trace_rs::trace;

    use super::{CHUNK, Cutter, Next, Reader, Received};

    const LIMIT: usize = 64 * 1024;
    const LONG: Duration = Duration::from_secs(30);

    fn all(input: impl Read + Send + 'static, limit: usize) -> Vec<Received> {
        let reader = Reader::start(Box::new(input), limit);
        let mut lines = Vec::new();
        while let Next::Received(received) = reader.next(LONG) {
            lines.push(received);
        }
        lines
    }

    fn line(text: &str) -> Received {
        Received::Line(text.as_bytes().to_vec())
    }

    #[trace("FR-280-AC-1", "FR-280-AC-4")]
    #[test]
    fn tc_1555_100_the_last_line_break_makes_no_line_and_a_missing_one_loses_none() {
        let read = |text: &'static str| all(Cursor::new(text), LIMIT);
        assert_eq!(read(""), Vec::<Received>::new());
        assert_eq!(read("a\nb\n"), [line("a"), line("b")]);
        assert_eq!(read("a\nb"), [line("a"), line("b")]);
        assert_eq!(
            read("a\n\nb\n\n"),
            [line("a"), line(""), line("b"), line("")]
        );
    }

    #[trace("FR-280-AC-10")]
    #[test]
    fn tc_1555_101_a_line_at_the_limit_is_kept_and_one_over_it_is_not() {
        let at = "x".repeat(LIMIT);
        let input = format!("{at}\n{at}y\nnext\n{at}z");
        assert_eq!(
            all(Cursor::new(input), LIMIT),
            [
                line(&at),
                Received::TooLong,
                line("next"),
                Received::TooLong
            ]
        );
    }

    #[trace("FR-280-AC-10")]
    #[test]
    fn tc_1555_102_a_line_without_an_end_is_never_held() {
        let mut cutter = Cutter::new(LIMIT);
        let chunk = vec![b'x'; CHUNK];
        let mut most = 0;
        for _ in 0..(64 * 1024 * 1024 / CHUNK) {
            assert!(cutter.push(&chunk, &mut |_| false), "no line has ended");
            most = most.max(cutter.pending.capacity() + chunk.len());
        }
        assert!(most <= 128 * 1024, "held {most} bytes");
        assert_eq!(cutter.end(), Some(Received::TooLong));
        assert_eq!(cutter.end(), None);
    }

    /// Gives `text` once, and then stays open and silent.
    struct Silent(Option<&'static str>);

    impl Read for Silent {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let Some(text) = self.0.take() else {
                std::thread::park();
                return Ok(0);
            };
            Cursor::new(text).read(buffer)
        }
    }

    #[trace("FR-280-AC-12")]
    #[test]
    fn tc_1555_103_lines_read_before_the_stop_are_still_given() {
        let reader = Reader::start(Box::new(Silent(Some("a\nb\nhalf"))), LIMIT);
        assert_eq!(reader.next(LONG), Next::Received(line("a")));
        reader.stop();
        assert_eq!(reader.rest(), Some(line("b")));
        assert_eq!(reader.rest(), None);
    }

    #[trace("FR-280-AC-11")]
    #[test]
    fn tc_1555_104_a_silent_source_does_not_block() {
        let reader = Reader::start(Box::new(Silent(None)), LIMIT);
        assert_eq!(reader.next(Duration::from_millis(1)), Next::Nothing);
        reader.stop();
        assert_eq!(reader.rest(), None);
    }

    struct Fails;

    impl Read for Fails {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("gone"))
        }
    }

    #[trace("FR-280-AC-4")]
    #[test]
    fn tc_1555_105_a_read_error_is_not_the_end_of_the_input() {
        assert_eq!(all(Fails, LIMIT), [Received::Broken]);
    }
}
