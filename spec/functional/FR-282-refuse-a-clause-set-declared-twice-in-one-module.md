---
id: FR-282
title: "Refuse a module that declares one clause set more than once"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/FR-137"
    type: "extends"
  - target: "ix://agent-ix/quire-rs/FR-067"
    type: "depends_on"
---

# FR-282: Refuse a module that declares one clause set more than once

## Description

The key of a clause set is its `authority`, `id` and exact `version`. When the
manifest of one module lists two files with the same key, the module does not say
which clauses the set holds. Quire keeps the first file, reports the second only when
its content differs, and does not name the files. The order of the manifest would then
decide whether a clause needs an approval, and which clauses apply.

Quoin SHALL refuse such a module wherever it reads clause sets, before it evaluates
or judges any of them. The crate `quoin-quire` owns this rule, so every program that
reads clause sets through it gives the same refusal.

## Behavior

- When the manifest of one module lists more than one entry with the same clause-set key, `quoin-quire` SHALL return the error `ClauseSetRepeated` with the code `QQ-1044`.
- The same rule and the same error SHALL hold for the entries of `crosswalk_sets` (quire-rs FR-101). Clause sets and crosswalk sets have keys of their own, so one key in both lists is no repetition. The error says which of the two kinds of set is repeated.
- The error SHALL name the module, its root, the key as `authority/id@version`, and every entry with that key as the manifest writes it, in the order of the manifest.
- The error SHALL NOT contain the text or title of a clause or of the set.
- `quoin-quire` SHALL refuse entries with equal content, and one file that is listed twice, in the same way. Equal files can differ after the next edit, and one rule needs no comparison.
- The refusal SHALL apply to each function of `quoin-quire` that evaluates a clause set, lists the declared keys, reads the clause policies, compares two versions or returns the restricted sets.
- When a function reads the complete installed module set, a repeated key in any module of that set SHALL refuse the call.
- When two different modules declare one key, `quoin-quire` SHALL load both. The caller owns that refusal, because only the caller knows whether the key is used.
- `quoin module install` SHALL refuse the module and leave the registry and the modules directory unchanged, also when a version of the module is already installed ([FR-019](./FR-019-manage-plugin-registry.md), [FR-137](./FR-137-detect-and-place-licensed-packs.md)).
- `quoin module list` SHALL show `"pack": null` and the refusal on the row of an installed module with a repeated key.
- `quoin module list` SHALL list every other module as before.

## Acceptance Criteria

| ID | Criteria | Verification |
|---|---|---|
| FR-282-AC-1 | For a module with two files of one key and different clauses, in either order of the manifest, each function named above returns `ClauseSetRepeated` with the module, the key and both files in the order of the manifest. | Test |
| FR-282-AC-2 | Two files with equal content, and one file listed twice, return the same error. The message contains no clause text and no title. | Test |
| FR-282-AC-3 | A repeated key in one module refuses the functions over an installed module set when another module is asked for. One key declared by two modules does not. | Test |
| FR-282-AC-4 | `quoin module install` of such a module exits non-zero, names the key and both files, and changes neither the registry nor the modules directory. This holds for a first install, for an installed module whose own source folder got the second file, and for one whose source folder is gone. | Test |
| FR-282-AC-5 | When an installed module gets a second file with the same key, `quoin module list` exits zero, shows `"pack": null` with the refusal on that row, and lists the other modules with their verdict. | Test |
| FR-282-AC-6 | For a module with two crosswalk-set files of one key, each function named above returns `ClauseSetRepeated` with the module, the key and both files, and the message says that a crosswalk set is repeated. A module with one clause set and one crosswalk set is read. | Test |

## Dependencies

- **Upstream**: [FR-019](./FR-019-manage-plugin-registry.md) (a refused install changes nothing); [FR-137](./FR-137-detect-and-place-licensed-packs.md); quire-rs FR-067 (clause sets).
- **Downstream**: the profile evaluation, clause discharge and crosswalks of Dossier read clause sets through `quoin-quire`.
