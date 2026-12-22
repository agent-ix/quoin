# Recorded analyzer results

One session of Engineering Assurance 0.19.0 with Cedar 4.14.1 and cvc5 1.3.1 made
these four files. They are its unchanged output. The repository was a copy of
`../facility` with three commits:

- `release-1`: the files as they are;
- `release-2`: one more line of text in `spec/T7.md`;
- `release-3`: `policies/turbine.cedar` replaced by `policies/widened.cedar`.

`quoin policy-analysis generate --policy-record spec/POLICY-turbine.md --watch personal`
wrote `questions` at `release-1` and `questions-widened` at `release-3`. `TOOLS` stands for
`--cedar <path> --cedar-version 4.14.1 --cvc5 <path> --cvc5-version 1.3.1`.

```sh
engineering-assurance cedar-analysis --questions questions/question-set.json --result read-only.json TOOLS
engineering-assurance cedar-analysis --questions questions-widened/question-set.json --result widened.json TOOLS
engineering-assurance cedar-analysis --questions questions/question-set.json --result unchanged.json TOOLS \
  --change-impact --repository . --from release-1 --to release-2
engineering-assurance cedar-analysis --questions questions/question-set.json --result change.json TOOLS \
  --change-impact --repository . --from release-2 --to release-3
```

The wind example of the documentation has no data classification, no role and no
role assignment. The records here add them for the test. The category
`personal` of `CLASS-T7` is not true of a turbine. The category for an
operational asset, `physical_operation`, is released in spec-objects-security
v0.28.0. The module version of these fixtures does not have it yet.
