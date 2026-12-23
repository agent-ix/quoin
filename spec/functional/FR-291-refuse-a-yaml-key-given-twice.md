---
id: FR-291
title: "Refuse a YAML document that gives a key twice"
type: FR
relationships:
  - target: "ix://agent-ix/quoin/NFR-008"
    type: extends
---
# FR-291: Refuse a YAML document that gives a key twice

## Description

When one mapping of a YAML document gives the same key more than once, Quoin SHALL
refuse the document and SHALL name the key and the lines of the two places.

YAML 1.2 requires the keys of a mapping to be different. A reader that keeps the
last value drops what the first one said, and the person who wrote the file sees
nothing. In a class policy, a manifest or the frontmatter of a requirement the
dropped part can be the one that would have failed a check.

## Inputs

- Every YAML text that Quoin reads through its YAML reader: module manifests and
  their mapping files, the frontmatter of documents, class and licence policies,
  OpenAPI documents, and workflow files that are kept as evidence.

## Outputs

- The value of the document, or an error. The error of a repeated key has the key,
  the line that gives it first and the line that gives it again.

## Behavior

- The reader SHALL look at every mapping, at any depth, also inside a sequence, in
  flow style and in a value that no caller asks for.
- Two keys SHALL count as the same key when they give the same key of the result.
  Quoin's result is JSON, where a key is a text, so `1` and `"1"`, `true` and
  `"true"`, and `~` and `null` are the same key. So is an alias of a key and the
  key itself.
- The merge key `<<` SHALL be an ordinary key. It belongs to YAML 1.1 and Quoin
  reads YAML 1.2, so nothing is merged. One `<<` in a mapping is accepted and two
  are a repeated key.
- The same key in two different mappings is not a repetition.
- The reader SHALL refuse a key whose text does not fit its tag, for example
  `!!int x`, and a key that is a sequence or a mapping, also through an alias.
- The reader SHALL compare keys before a value can be lost. It expands no alias for
  the comparison.
- For the frontmatter of a document the lines SHALL be those of the document, where
  the opening `---` is line 1.
- A command that cannot read a document for this cause SHALL name the document.

## Acceptance Criteria

| ID | Criteria | Verification |
|----|----------|--------------|
| FR-291-AC-1 | A repeated key at the top level, in a nested mapping, in a mapping inside a sequence, in a flow mapping and in a mapping that is itself the value of an anchor is refused each time. The error has the key and both lines. | Test |
| FR-291-AC-2 | `1` beside `"1"`, `true` beside `"true"`, `~` beside `null`, a key beside an alias of it and a tagged key beside the same key without the tag are each refused. | Test |
| FR-291-AC-3 | A mapping with one `<<` is read with `<<` as a key, and nothing is merged. A mapping with two is refused. | Test |
| FR-291-AC-4 | A document that has the same key in two mappings of a sequence, in a mapping and in the mapping inside it, and as a key and a value gives every one of its values. | Test |
| FR-291-AC-5 | The readers that refuse aliases or limit the depth refuse a repeated key too. A document that is refused for an alias or its depth has that error, also when it has a repeated key. | Test |
| FR-291-AC-6 | A key that does not fit its tag is refused, and the keys after it are not read as values. A sequence or mapping as a key is refused, written in place and through an alias. | Test |
| FR-291-AC-7 | A repeated key in the frontmatter of a bundle document, of a measurement plan in the repository, of an earlier revision of a plan and in the workflow file of a release record gives an error with the path of the file and the line in the file. | Test |
| FR-291-AC-8 | `quoin catalog list` exits non-zero for a module whose manifest repeats a key, prints no catalog and names the manifest. | Test |
| FR-291-AC-9 | `quoin evidence record` exits non-zero for a licence policy that repeats a key, records nothing and names the policy file, the key and both lines. | Test |

## Dependencies

- **Upstream**: [NFR-008](../non-functional/NFR-008-strict-manifest-parsing.md)
  asks for the same of a corrupt manifest.
- **Downstream**: every requirement whose input is YAML.
