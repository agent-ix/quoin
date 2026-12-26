---
type: how-to
---

# See contract changes on a pull request

Copy [the workflow](pull-request.yml) to `.github/workflows/contract-impact.yml`
in the repository you want to review. Set the repository variable
`QUOIN_CONTRACT_IMPACT_VERSION` to the exact Quoin release that includes
`quoin import impact`. Set `QUOIN_CODING_AGENT_IDS` to the comma-separated
numeric GitHub account IDs of your coding agents. The check uses the pull
request author's account ID. An absent account list leaves attribution
unknown. This flag describes the configured PR account, so commits an agent
made through a person's account need separate provenance.

The check compares the PR head with its common ancestor on the target branch.
It puts
the report in the **Contract impact** job summary. It runs the same analysis
for every author. Treat it as an advisory check. Exit 1 means the summary
contains a usable result with gaps to review.

GitHub runs the example in the pull request merge context. A pull request
that edits the workflow can therefore change the check that produces its
own summary. Use a workflow definition controlled outside the pull request
under review when the result must serve as trusted review evidence.

## Try a repository with only OpenAPI

Commit a file named `openapi.yaml` with two operations. Change one operation
in a second commit and open a pull request. The job summary lists the changed
method and path and the service named by `info.title`.

To preview the report from the repository, run:

```sh
quoin --no-project-config import impact --base HEAD^ --head HEAD --markdown
quoin --no-project-config import contracts --revision HEAD
```

The inventory is regenerated from the named Git commit each time. The JSON
report is the default for `import impact`. OpenAPI accepts JSON and YAML.
Protobuf uses tracked `.proto` sources, with imports rooted at the repository.
Use `*.schema.json` or the `$schema` member to identify JSON Schema sources.
Local JSON pointer references resolve within the selected Git revision.
Unresolved, remote, and dynamic references appear as coverage gaps.

The check analyses requirements, contracts and services. A changed record
under `spec/` of any other `type`, such as a control, is listed under
**Coverage gaps** with its path, type and side as not analysed, and the
coverage is then incomplete. Review those records yourself.

## Link written specifications

Pass `--namespace OWNER/REPO` to match the repository in Quire addresses.
Letter case in the owner and repository makes no difference.
Use `relationships` in `spec/` artifacts to link to a requirement, interface,
endpoint, contract, service, or a native record. Architecture declarations
can also use a `Relationships` table with `Name`, `Verb`, `Target` and
`Multiplicity` columns. Tag a service described by an Architecture
`part` with `service`. Reference a native record by its path
and locator. For example, use
`ix://example/shop/openapi.yaml#/paths/~1orders/get` for `GET /orders`.
For protobuf, put the qualified symbol after the hash. A link with your own
namespace, or a local ID, that names no record and no contract is a coverage
gap, whether or not the pull request touches it. A link with a fragment leads to
the record before the `#`, and one to a criterion, constraint or measure leads to
the record that declares it.

The trace marks of the installed modules, such as Rust `#[implements]` and
C++ `IX_IMPLEMENTS`, link changed source symbols to a requirement or an id that it
declares, as `quoin matrix` does. A mark with the id of a test case leads to what
the test case verifies. Install the modules with
`quoin module ensure-defaults`; without them each changed source file is a
coverage gap. Modules installed before the C++ marks were added need an update
with the same command. A source file that `quoin matrix` leaves out, such as a
test fixture or a file of a nested project, is a coverage gap too. The report identifies which revision supplied each relationship.

To include the FR-062 dependency graph, pass `--graph-export`,
`--graph-premises`, `--graph-audit`, and `--graph-revision` together. The
graph revision must be the full head commit of the comparison. Use the
same head to produce all graph inputs.
