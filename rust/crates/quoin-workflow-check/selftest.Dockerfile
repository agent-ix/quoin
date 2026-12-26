# SPDX-License-Identifier: AGPL-3.0-or-later
# Copyright (C) 2026 Agent-IX

# The machine `quoin selftest --run` is rehearsed on: the program, its runner
# files and nothing else. The build context is the staging folder that
# `quoin-workflow-check selftest-container` writes. The base has the same or a
# newer C library than the machine that built the programs.
FROM ubuntu:26.04
COPY quoin /usr/local/bin/quoin
COPY cache /opt/kit/cache
ENV QUOIN_SELFTEST_CACHE_DIR=/opt/kit/cache
USER ubuntu
WORKDIR /tmp
