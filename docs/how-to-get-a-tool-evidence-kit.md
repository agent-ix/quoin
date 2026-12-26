---
type: how-to
description: Get the evidence kit of a released Quoin, quire-cli or Engineering Assurance, or write one on your own machine.
---

# Get a tool evidence kit

A tool evidence kit is one Markdown document about one release of one tool, for
your safety assessor. It states the intended use, each claimed function with the
result of its tests and fault check, the known-defect records the release embeds
and the limits. The tool classification places for IEC 61508, ISO 26262 and
DO-330 are blank for your assessor. The kit states test outcomes; it is not a
certificate.

The three tools have one kit each, because they are released and classified
separately.

| Tool | Linux targets | Steps for the tool |
| --- | --- | --- |
| Quoin | x86_64, aarch64 (`gnu`) | [Run Quoin's offline self-tests](how-to-run-quoin-self-tests.md) |
| quire-cli (`quire`) | x86_64, aarch64 (`musl`) | [Run the self-tests](https://github.com/agent-ix/quire-cli/blob/main/docs/how-to-run-quire-self-tests.md) |
| Engineering Assurance | x86_64 (`gnu`) | [Run the self-tests on your machine](https://github.com/agent-ix/engineering-assurance/blob/main/docs/how-to-run-the-self-tests.md) |

## Read the kit of a release

A release that carries kits has, beside the program and the self-test runner
archive:

- the kit, a `.md` file with `evidence-kit` and the version in its name;
- the run record it was written from, a `.json` file with `selftest-record` in
  its name.

A release made before the kits has no such files. These two files describe the
run on the machine that built the release, not yours.

## Write the kit on your machine

1. Install the program and the runner archive of the same version, as the steps
   for the tool say. This is the only step that uses the network.
2. In an empty folder, run:

   ```sh
   <program> selftest --run --out record.json --kit evidence-kit.md
   ```

   `<program>` is `quoin`, `quire` or `engineering-assurance`.

## Result

Exit status 0 means every shipped test passed. Otherwise the status is not 0,
and the kit, when written, marks the function of each failed test `fail`. An
existing kit file is never overwritten.
