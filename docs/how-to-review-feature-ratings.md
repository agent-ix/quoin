---
type: how-to
title: Review supplier feature ratings
description: List each functional requirement with the risk rating a supplier recorded for it.
---

# Review supplier feature ratings

List each functional requirement with the risk rating recorded for it, and find
the ones nobody has rated.

## Before you start

You need Quoin, the default modules (`quoin module ensure-defaults`) and a
checkout of the supplier's repository. Its requirements are under
`spec/functional/`, and its ratings are `FeatureRiskRating` documents with
`scope: supplier` under `spec/validation/`.

Run the commands from that repository's root. `--repo-id` is the `org/repo` name
that the ratings use in their `ix://` targets, here `agent-ix/quoin` for a Quoin
checkout.

Follow these steps:

1. List the ratings.
2. Read the result as data when a script needs it.

## List the ratings

```sh
quoin validation ratings --repo . --repo-id agent-ix/quoin --coverage
```

Each line is one requirement:

```text
FR-001: rated (rating IDs: FRR-001; values: FRR-001=not_high_process_risk)
```

A requirement with no rating reads `unrated (rating IDs: none; values: none)`.

`rated` means a rating document names the requirement. It does not say that a
person accepted the rating. Leave out `--coverage` to omit the values.

## Read the result as data

```sh
quoin validation ratings --repo . --repo-id agent-ix/quoin --coverage --json
```

Each entry of `features` has a `feature_id`, a `status`, its `rating_ids` and
its `rating_values`. `unreadable` lists documents the command could not read.

## Result

You have the rated and unrated requirements. The command reports what the
documents say and does not change them. To replace a rating for your own use,
[rate a tool feature](https://github.com/agent-ix/engineering-assurance/blob/main/docs/how-to-accept-a-feature-risk-rating.md).
