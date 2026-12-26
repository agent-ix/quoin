# Recorded analyzer results

The four result files are unchanged output of Engineering Assurance 0.20.0 with
Cedar 4.14.1 and cvc5 1.3.1. `run.json` names those versions and the SHA-256 of
both policy texts, of the schema and of each result. A test compares it with the
files here and needs no solver. The results name the policies by path and hold
no digest, so `run.json` alone binds them to the files. To make the files again, run at the repository
root, with the absolute paths of the programs:

```sh
QUOIN_TEST_ENGINEERING_ASSURANCE=/abs/engineering-assurance \
QUOIN_TEST_CEDAR=/abs/cedar QUOIN_TEST_CVC5=/abs/cvc5 \
  make policy-analysis-wind-record
```

The run uses a copy of `../facility` with three commits:

- `release-1`: the files as they are;
- `release-2`: one more line of text in `spec/T7.md`;
- `release-3`: `policies/turbine.cedar` replaced by `policies/widened.cedar`.

`read-only.json` and `widened.json` answer the questions of `release-1` and
`release-3`. `unchanged.json` compares `release-1` with `release-2`, and
`change.json` compares `release-2` with `release-3`. Cedar may list the entities
of a counterexample in another order from run to run.

The wind example of the documentation has no data classification, no role and no
role assignment. The records here add them for the test. The category
`personal` of `CLASS-T7` is not true of a turbine. The category for an
operational asset, `physical_operation`, is released in spec-objects-security
v0.28.0. The module version of these fixtures does not have it yet.
