# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Agent-IX

# Native Quoin build, test, and delivery entrypoints. The published executable
# is built from the Rust workspace; pnpm supplies semantic schema inputs.
# The published executable needs no source checkout or Node CLI shell.

RUST_DIR := $(CURDIR)/rust
CARGO_TARGET := $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR),$(RUST_DIR)/target)
CARGO_TARGET_FLAG := --target-dir $(CARGO_TARGET)
CHANGE_ASSURANCE := $(RUST_DIR)/crates/quoin-change-assurance
QUIRE ?= quire
# Pass explicit roots for the complete isolated module set. In particular,
# spec-artifacts-process must be the current revision that registers
# IntendedUse and FeatureRiskRating. Example:
# make spec-validation QUIRE_MODULE_ARGS='--module /tmp/modules/spec-artifacts-iso --module /tmp/modules/spec-artifacts-process ...'
QUIRE_MODULE_ARGS ?=

.PHONY: build test lint format clean rust-build rust-fmt rust-lint rust-deny rust-test rust-test-jev rust-gate build-inputs help evidence spec-validation
.PHONY: change-assurance-schemas change-assurance-schemas-check

build: rust-build

# Workflow definitions ship beside plugin skills. This install supplies only
# semantic schema build inputs; the archived workflow provider is not used.
build-inputs:
	@pnpm install --frozen-lockfile --config.userconfig=/dev/null --registry=https://registry.npmjs.org/ --@agent-ix:registry=https://registry.npmjs.org/ --store-dir $(CARGO_TARGET)/pnpm-store || { rc=$$?; \
	  echo "build-inputs: 'pnpm install --frozen-lockfile' failed (exit $$rc); the pnpm error is above. It uses npmjs with a target-local store and an empty user config. Retry waits are bounded by pnpm-workspace.yaml." >&2; \
	  exit $$rc; }

# Validate that every asset was emitted before comparing or replacing either.
define with-change-assurance-schemas
	@set -eu; \
	mkdir -p "$(CARGO_TARGET)"; \
	schema_output=$$(mktemp -d "$(CARGO_TARGET)/change-assurance-schemas.XXXXXXXX"); \
	trap 'rm -r -- "$$schema_output"' EXIT; \
	node_modules/.bin/tsp compile "$(CHANGE_ASSURANCE)/typespec" --output-dir "$$schema_output"; \
	ls "$$schema_output/change-assurance-record-v2.schema.json" \
	   "$$schema_output/verification-receipt-v2.schema.json" \
	   "$$schema_output/external-baseline-mapping-v1.schema.json" >/dev/null; \
	$(1)
endef

change-assurance-schemas:
	$(call with-change-assurance-schemas,cp \
		"$$schema_output/change-assurance-record-v2.schema.json" \
		"$$schema_output/verification-receipt-v2.schema.json" \
		"$$schema_output/external-baseline-mapping-v1.schema.json" "$(CHANGE_ASSURANCE)/schemas/")

change-assurance-schemas-check:
	$(call with-change-assurance-schemas,\
		diff -u "$(CHANGE_ASSURANCE)/schemas/change-assurance-record-v2.schema.json" "$$schema_output/change-assurance-record-v2.schema.json"; \
		diff -u "$(CHANGE_ASSURANCE)/schemas/verification-receipt-v2.schema.json" "$$schema_output/verification-receipt-v2.schema.json"; \
		diff -u "$(CHANGE_ASSURANCE)/schemas/external-baseline-mapping-v1.schema.json" "$$schema_output/external-baseline-mapping-v1.schema.json")

test: rust-gate

lint: rust-lint

format: rust-fmt

clean:
	cd $(RUST_DIR) && cargo clean $(CARGO_TARGET_FLAG)

rust-build: build-inputs
	cd $(RUST_DIR) && cargo build --workspace --locked $(CARGO_TARGET_FLAG)

rust-fmt:
	cd $(RUST_DIR) && cargo fmt --all

rust-lint: build-inputs
	cd $(RUST_DIR) && cargo fmt --all --check
	cd $(RUST_DIR) && cargo clippy --workspace --all-targets --all-features --locked $(CARGO_TARGET_FLAG) -- -D warnings

rust-deny:
	cd $(RUST_DIR) && cargo deny check

rust-test: build-inputs
	cd $(RUST_DIR) && cargo run --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-workflow-check -- inventory "$(CURDIR)"
	cd $(RUST_DIR) && cargo test --workspace --exclude quoin-jev --locked --no-fail-fast -j 4 $(CARGO_TARGET_FLAG) -- --test-threads=4
	$(MAKE) rust-test-jev

# Other workspace crates enable serde_json/arbitrary_precision, which changes
# how quoin-jev reads numbers.
rust-test-jev:
	cd $(RUST_DIR) && cargo test -p quoin-jev --locked --no-fail-fast -j 4 $(CARGO_TARGET_FLAG) -- --test-threads=4

rust-gate: rust-lint rust-deny rust-test workflow-test
	@echo "rust-gate: fmt, clippy -D warnings, cargo deny, tests and installed workflow scenarios passed"

help:
	@echo "Native Quoin targets: build, test, lint, format, clean, evidence"

# Validate the complete specification bundle and require feature-risk coverage
# for every functional requirement.
spec-validation:
	@test -n "$(QUIRE_MODULE_ARGS)" || { echo "set QUIRE_MODULE_ARGS to explicit isolated module roots, including current spec-artifacts-iso and spec-artifacts-process" >&2; exit 2; }
	$(QUIRE) validate --scope . --okf --severity trace:feature-without-risk-rating=error $(QUIRE_MODULE_ARGS)

# Run the Rust suite under cargo-nextest (JUnit writer), add each test's trace
# tags to the report, and bind the run into spec/evidence with
# `quoin evidence record`. Needs `cargo install cargo-nextest --locked`.
# The tests' own exit status is returned after the run is recorded, so a red
# suite is recorded as red rather than skipped.
#
# As in `rust-test`, `quoin-jev` is built and run apart from the rest of the
# workspace (other crates enable serde_json/arbitrary_precision). Both parts
# are listed in the expected-test inventory and their reports are combined
# into the one recorded run. nextest's store is placed under the selected
# Cargo target directory, so CARGO_TARGET_DIR is honoured.
EVIDENCE_DIR := $(CARGO_TARGET)/nextest/evidence
NEXTEST_STORE_CONFIG := $(CARGO_TARGET)/nextest-store.toml
NEXTEST_FLAGS := --locked $(CARGO_TARGET_FLAG) --tool-config-file quoin:$(NEXTEST_STORE_CONFIG)
NEXTEST_WORKSPACE := --workspace --exclude quoin-jev
NEXTEST_JEV := -p quoin-jev

evidence: build-inputs
	@command -v cargo-nextest >/dev/null || { echo "evidence: cargo-nextest is not installed (cargo install cargo-nextest --locked)"; exit 1; }
	@( cd $(RUST_DIR) && cargo build --locked --quiet $(CARGO_TARGET_FLAG) -p quoin-cli --bin quoin ) || exit 1; \
	mkdir -p $(EVIDENCE_DIR); \
	rm -f $(EVIDENCE_DIR)/junit.xml $(EVIDENCE_DIR)/junit-workspace.xml $(EVIDENCE_DIR)/junit-jev.xml $(EVIDENCE_DIR)/junit-traced.xml; \
	printf '[store]\ndir = "%s"\n' "$(CARGO_TARGET)/nextest" > $(NEXTEST_STORE_CONFIG) || exit 1; \
	( cd $(RUST_DIR) && cargo nextest list $(NEXTEST_WORKSPACE) --message-format json $(NEXTEST_FLAGS) ) > $(EVIDENCE_DIR)/inventory-workspace.json || exit 1; \
	( cd $(RUST_DIR) && cargo nextest list $(NEXTEST_JEV) --message-format json $(NEXTEST_FLAGS) ) > $(EVIDENCE_DIR)/inventory-jev.json || exit 1; \
	$(CARGO_TARGET)/debug/quoin evidence suite-context --suite SUITE-001 \
		--nextest-list $(EVIDENCE_DIR)/inventory-workspace.json --nextest-list $(EVIDENCE_DIR)/inventory-jev.json \
		--out $(EVIDENCE_DIR)/suite-context.json || exit 1; \
	status=0; \
	( cd $(RUST_DIR) && cargo nextest run $(NEXTEST_WORKSPACE) --profile evidence $(NEXTEST_FLAGS) ) || status=$$?; \
	test -f $(EVIDENCE_DIR)/junit.xml || { echo "evidence: nextest wrote no JUnit report for the workspace"; exit 1; }; \
	mv $(EVIDENCE_DIR)/junit.xml $(EVIDENCE_DIR)/junit-workspace.xml || exit 1; \
	jev_status=0; \
	( cd $(RUST_DIR) && cargo nextest run $(NEXTEST_JEV) --profile evidence $(NEXTEST_FLAGS) ) || jev_status=$$?; \
	test -f $(EVIDENCE_DIR)/junit.xml || { echo "evidence: nextest wrote no JUnit report for quoin-jev"; exit 1; }; \
	mv $(EVIDENCE_DIR)/junit.xml $(EVIDENCE_DIR)/junit-jev.xml || exit 1; \
	test $$status -ne 0 || status=$$jev_status; \
	( cd $(RUST_DIR) && cargo run --locked --quiet $(CARGO_TARGET_FLAG) -p quoin-suite-trace -- \
		--repo $(CURDIR) --junit $(EVIDENCE_DIR)/junit-workspace.xml --junit $(EVIDENCE_DIR)/junit-jev.xml \
		--out $(EVIDENCE_DIR)/junit-traced.xml ) || exit 1; \
	record_status=0; \
	$(CARGO_TARGET)/debug/quoin evidence record --repo $(CURDIR) --suite SUITE-001 --kind Unit --adapter junit \
		--tool "cargo-nextest $$(cargo nextest --version | sed -n '1s/^cargo-nextest //;1s/ .*//p')" \
		--timestamp "$$(jq -er .timestamp $(EVIDENCE_DIR)/suite-context.json)" \
		--results $(EVIDENCE_DIR)/junit-traced.xml --json > $(EVIDENCE_DIR)/recorded.json || record_status=$$?; \
	test $$record_status -le 1 || exit $$record_status; \
	$(CARGO_TARGET)/debug/quoin matrix --repo $(CURDIR) --json > $(EVIDENCE_DIR)/matrix.json || exit 1; \
	$(CARGO_TARGET)/debug/quoin evidence retain-suite \
		--run "$$(jq -er .run_path $(EVIDENCE_DIR)/recorded.json)" \
		--context $(EVIDENCE_DIR)/suite-context.json \
		--matrix $(EVIDENCE_DIR)/matrix.json --out $(EVIDENCE_DIR)/normal-suite-record.json || exit 1; \
	if test $$status -ne 0; then exit $$status; else exit $$record_status; fi

# Set IX_FLOW_PACKAGE to a built local ix-flow package when testing a host API
# change before its npmjs release; dependencies still resolve from npmjs.
.PHONY: workflow-test workflow-test-runtime
workflow-test-runtime:
	@if [ -n "$(IX_FLOW_PACKAGE)" ]; then \
	  npm install --prefix $(CARGO_TARGET)/workflow-runner --userconfig /dev/null --cache=$(CARGO_TARGET)/npm-cache --registry=https://registry.npmjs.org/ --@agent-ix:registry=https://registry.npmjs.org/ --ignore-scripts --no-audit --no-fund "$(IX_FLOW_PACKAGE)"; \
	else \
	npm install --prefix $(CARGO_TARGET)/workflow-runner --userconfig /dev/null --cache=$(CARGO_TARGET)/npm-cache --registry=https://registry.npmjs.org/ --@agent-ix:registry=https://registry.npmjs.org/ --ignore-scripts --no-audit --no-fund @agent-ix/ix-flow@0.4.1; \
	fi

workflow-test: rust-build workflow-test-runtime
	cd $(RUST_DIR) && cargo run --locked $(CARGO_TARGET_FLAG) -p quoin-workflow-check -- smoke $(CARGO_TARGET)/debug/quoin $(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js $(CURDIR)
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::tc_fr021_review_and_plan_require_human_acknowledgement -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::tc_fr021_packaged_install_runs_plugin_workflow_without_credentials -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::fr095_review_workflow_enforces_live_contracts -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::formalize_failures_return_to_drafting_with_diagnostics -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::formalize_refuted_analysis_returns_to_drafting_with_retry_record -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::formalize_criterion_tests::a_scripted_valid_draft_reaches_awaiting_approval -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::formalize_criterion_tests::two_failures_then_a_valid_draft_reset_the_next_failure_count -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check --features workflow-test smoke::tests::design_gate_context_is_seeded_and_protected -- --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check smoke::tests::design_gate_refuses_runner_without_host_api_before_run_creation -- --ignored --exact --test-threads=4
	cd $(RUST_DIR) && QUOIN_BINARY=$(CARGO_TARGET)/debug/quoin IX_FLOW_RUNNER=$(CARGO_TARGET)/workflow-runner/node_modules/@agent-ix/ix-flow/bin/ix-flow.js QUOIN_PLUGIN_ROOT=$(CURDIR) cargo test --locked $(CARGO_TARGET_FLAG) -j 4 -p quoin-workflow-check smoke::tests::design_gate_refuses_incompatible_host_api_before_run_creation -- --ignored --exact --test-threads=4

# Rehearse `quoin selftest` of this source in a container with no network, then
# with a seeded fault that it must report (FR-235-AC-16). Needs Docker.
.PHONY: verify-selftest-container
verify-selftest-container: build-inputs
	cd $(RUST_DIR) && cargo run --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-workflow-check -- selftest-container

# Run the real analyzer on the wind command policy before and after it is
# widened, and write the results into the fixture (FR-275-AC-25).
.PHONY: policy-analysis-wind-record
policy-analysis-wind-record: build-inputs
	@: "$${QUOIN_TEST_ENGINEERING_ASSURANCE:?set it to the absolute path of engineering-assurance 0.20.0}"
	@: "$${QUOIN_TEST_CEDAR:?set it to the absolute path of cedar 4.14.1 with the analyze feature}"
	@: "$${QUOIN_TEST_CVC5:?set it to the absolute path of cvc5 1.3.1}"
	cd $(RUST_DIR) && cargo test --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-cli --test integration policy_analysis::kept_run::record_the_wind_run -- --ignored --exact


.PHONY: skill-test
skill-test:
	python3 tests/scripts/check_gap_analysis.py

.PHONY: skill-behavior-test
skill-behavior-test:
	python3 tests/scripts/check_gap_instruction_behavior.py

# Customer journey regression on the products of a stack file. The checker runs
# twice, retains both results (including blocked prerequisites), and enforces
# semantic agreement.
.PHONY: acceptance-suite
acceptance-suite:
	cd $(RUST_DIR) && cargo run --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-workflow-check -- customer-journey "$(ACCEPTANCE_STACK)" "$(ACCEPTANCE_OUT)"

# Break each rule that decides "healthy", run only the tests named for it, and
# fail on a break none of them notices (rust/crates/quoin-workflow-check/src/breaks).
# BREAKS selects some by name; BREAKS=--check only verifies they still apply.
.PHONY: break-run
break-run: build-inputs
	cd $(RUST_DIR) && cargo run --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-workflow-check -- breaks "$(CURDIR)" $(BREAKS)

# Behavioral mutation of the NFR-042 kernels (needs cargo-mutants). The full run
# is long; MUTANTS_ARGS narrows it, e.g. MUTANTS_ARGS='--shard 0/40'.
.PHONY: mutation-test
mutation-test: build-inputs
	cd $(RUST_DIR) && cargo run --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-workflow-check -- mutation "$(CURDIR)" "$(CARGO_TARGET)/mutation/$$(date -u +%Y%m%dT%H%M%SZ)" $(MUTANTS_ARGS)

# The signed-approval chain against a real engineering-assurance, git and
# ssh-keygen. A missing one fails; it is not a skip.
.PHONY: e2e-signing
e2e-signing: build-inputs
	@: "$${QUOIN_TEST_ENGINEERING_ASSURANCE:?set it to the absolute path of engineering-assurance 0.20.0 or later}"
	cd $(RUST_DIR) && cargo test --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-cli --test integration tc_plat_1789_signed_approval_chain -- --ignored --test-threads=4

# The README's install and first-evidence commands as a new user runs them
# (FR-112-AC-12). `ONBOARDING_BINARY=` walks the released quoin.
ONBOARDING_BINARY ?= $(CARGO_TARGET)/debug/quoin

.PHONY: onboarding-test onboarding-test-container

onboarding-test: build-inputs
	cd $(RUST_DIR) && cargo build --locked -j 4 -p quoin-cli --bin quoin $(CARGO_TARGET_FLAG)
	cd $(RUST_DIR) && QUOIN_ONBOARDING_BINARY=$(ONBOARDING_BINARY) cargo test --locked -j 4 -p quoin-cli --test onboarding $(CARGO_TARGET_FLAG) -- --ignored --test-threads=4

onboarding-test-container:
	docker build -f Dockerfile.onboarding -t quoin-onboarding .
	docker run --rm quoin-onboarding

# The release checks use the integration binary of the tagged checkout.
# A successful cargo invocation with zero selected tests is not evidence.
RELEASE_REPORTS := $(abspath $(CARGO_TARGET))/release-checks
RELEASE_TEST := cargo test --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-cli --test integration --features release-tools
RELEASE_BINDING := tc_release_artifact::every_release_test_criterion_has_a_passing_binding
RELEASE_TOOLS := release_tools::run_selected_tools
EXTERNAL_TESTS := release-lean-test release-filament-test release-policy-test release-reqif-test release-network-test
.PHONY: release-binding-test release-signed-binding-test $(EXTERNAL_TESTS) policy-analysis-real-test
release-binding-test:
	mkdir -p "$(RELEASE_REPORTS)"
	cd $(RUST_DIR) && $(RELEASE_TEST) -- release_binding_gate_derives tc_fr186_inspection_criterion tc_plat3196_false_passes::release_provenance incomplete_lean_installation --test-threads=4 --logfile "$(RELEASE_REPORTS)/quoin-cli.log"
	cd $(RUST_DIR) && cargo test --locked -j 4 $(CARGO_TARGET_FLAG) -p quoin-workflow-check --test integration -- tc_fr186_uploaded_artifact tc_013_tag_attestation_preserves_manual_release_paths:: tc_fr102_first_party_crates tc_fr112_manual_release_builds_the_named_tag --test-threads=4 --logfile "$(RELEASE_REPORTS)/quoin-workflow-check.log"
	IX_HOME="$(abspath $(CARGO_TARGET))/release-modules" $(CARGO_TARGET)/debug/quoin module ensure-defaults --no-project-config
	cd $(RUST_DIR) && IX_HOME="$(abspath $(CARGO_TARGET))/release-modules" QUOIN_RELEASE_REPORTS="$(RELEASE_REPORTS)" $(RELEASE_TEST) -- --ignored --exact $(RELEASE_BINDING) --test-threads=4 --logfile "$(RELEASE_REPORTS)/bindings.log"
	grep -Fx 'ok $(RELEASE_BINDING)' "$(RELEASE_REPORTS)/bindings.log"

release-signed-binding-test:
	cd $(RUST_DIR) && $(RELEASE_TEST) -- --ignored --exact tc_release_artifact::signed_release_artifact_covers_every_test_criterion --test-threads=4

$(EXTERNAL_TESTS): release-%-test:
	mkdir -p "$(RELEASE_REPORTS)"
	cd $(RUST_DIR) && QUOIN_RELEASE_REPORTS="$(RELEASE_REPORTS)" QUOIN_RELEASE_TOOL_SET=$* $(RELEASE_TEST) -- --ignored --exact $(RELEASE_TOOLS) --test-threads=4 --logfile "$(RELEASE_REPORTS)/$*.log"
	grep -Fx 'ok $(RELEASE_TOOLS)' "$(RELEASE_REPORTS)/$*.log"

policy-analysis-real-test: release-policy-test
