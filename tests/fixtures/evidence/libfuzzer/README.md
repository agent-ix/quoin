# Captured libFuzzer logs

Real output of `libfuzzer-sys` 0.4.13, built with `nightly-2026-08-21` and
AddressSanitizer. Only the path of the build folder was replaced, by `/work`.

The fuzz target fails on an input that starts with `FU`, in the way that the
name of the log says. Each run had the options `-runs=200000 -seed=7 -max_len=16`,
except the interrupted one, which had no `-runs`.

| Log | What the target does | Further options | Exit status |
| --- | --- | --- | --- |
| `clean.log` | nothing | | 0 |
| `crash.log` | reads behind the end of a buffer | | 1 |
| `panic.log` | panics | | 77 |
| `timeout.log` | does not return | `-timeout=1` | 70 |
| `oom.log` | allocates 200 MiB | `-malloc_limit_mb=64` | 71 |
| `leak.log` | leaks 32 bytes | | 77 |
| `crash-at-start.log` | reads behind the end of a buffer before the first input | | 1 |
| `interrupted.log` | nothing; the process gets `SIGINT` after 2 seconds | | not recorded |
