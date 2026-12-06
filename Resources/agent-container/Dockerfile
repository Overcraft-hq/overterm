# Overterm's agent container image, `overterm/agent:2` (AgentContainers.image).
# Built locally from the app's Resources, never pushed; the container stage's
# design is the container analysis (Section 12) and
# docs/design/sandbox/container-spikes.md. Linux projects only.
#
# The agent is `agent` (uid 1000), with no sudo: packages come with this
# image or through mise, so the agent never becomes root and stage 2's
# network policy (outside the container) stays out of its reach.
#
# The base is pinned by digest: trixie-slim's multi-platform index as Docker
# Hub listed it on 2026-12-06 (pushed 2026-11-24; arm64 and amd64 both in it).
# A newer base is a new digest here and a new image tag (AgentContainers.image).
ARG BASE=debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
FROM ${BASE}

# Claude Code at the host's version (the native installer); its updater off.
ARG CLAUDE_CODE_VERSION=2.1.310

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    DISABLE_AUTOUPDATER=1

# git, the tools agents reach for, `procps` for `top`, `socat` for stage 2's
# port forward, the compilers native packages need, ncurses-term for the
# terminals' terminfo. No sudo.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        bash build-essential ca-certificates curl gh git jq less ncurses-term \
        procps python3 ripgrep socat unzip xz-utils \
    && rm -rf /var/lib/apt/lists/* \
    && (dpkg -s sudo >/dev/null 2>&1 && apt-get purge -y sudo || true)

RUN groupadd --gid 1000 agent \
    && useradd --uid 1000 --gid 1000 --create-home --home-dir /home/agent --shell /bin/bash agent

COPY --chown=1000:1000 --chmod=0644 gitconfig /home/agent/.gitconfig

USER agent
WORKDIR /home/agent
ENV PATH=/home/agent/.local/bin:/home/agent/.local/share/mise/shims:${PATH}

# mise for the project's own tools (mise.toml, .tool-versions, .nvmrc…).
RUN curl -fsSL https://mise.run | sh

RUN curl -fsSL https://claude.ai/install.sh | bash -s "${CLAUDE_CODE_VERSION}"

# Claude Code's folder, the agent's own: the repository's identity volume is
# mounted here (CLAUDE_CONFIG_DIR names it), and a new volume takes this
# folder's owner — without it the volume would be root's and /login could
# not be kept. Nothing of this Mac's ~/.claude is ever copied in.
RUN mkdir -p /home/agent/.claude && chmod 0700 /home/agent/.claude

# Overterm mounts the worktree at its host path and works there; the
# container's own process only waits (`docker exec` brings the agent).
CMD ["sleep", "infinity"]
