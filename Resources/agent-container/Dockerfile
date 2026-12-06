# Overterm's agent container image, `overterm/agent:3` (AgentContainers.image).
# Built locally from the app's Resources, never pushed; the container stage's
# design is the container analysis (Section 12) and
# docs/design/sandbox/container-spikes.md. Linux projects only.
#
# The agent is `agent` (uid 1000), with no sudo: packages come with this
# image or through mise, so the agent never becomes root and the network
# policy (the egress container, outside the agent's) stays out of its reach.
#
# The base is pinned by digest: trixie-slim's multi-platform index as Docker
# Hub listed it on 2026-12-06 (pushed 2026-11-24; arm64 and amd64 both in it).
# A newer base is a new digest here and a new image tag (AgentContainers.image).
ARG BASE=debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
FROM ${BASE}

# Claude Code at the host's version (the native installer); its updater off.
ARG CLAUDE_CODE_VERSION=2.1.310

# Codex CLI, pinned: the release's static (musl) binary for the build's
# architecture, checked against the SHA-256 GitHub lists for that asset of
# rust-v0.174.0 (the version Overterm's sandbox flags were checked with).
# A newer Codex is a new version and two new digests here, and a new image
# tag (AgentContainers.image).
ARG CODEX_VERSION=0.174.0
ARG CODEX_SHA256_ARM64=0e9d1672dababe7ff0acdb78126d44faefaba7481805e7f1adad6f96e371275f
ARG CODEX_SHA256_AMD64=f724403204e9c42ce4d4f7d4a3de15b1d7aadb267cd0dd86e1f8d6e6da54aca1
ARG TARGETARCH

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8 \
    DISABLE_AUTOUPDATER=1

# git, the tools agents reach for, `procps` for `top`, `python3` for the
# egress (`egress.py`), `socat` for a hand-made forward, the compilers native packages need, ncurses-term for the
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

# The egress the network policy runs in a second container from this image
# (AgentEgressSpec): Python's standard library only, root's and read-only.
COPY --chmod=0755 egress.py /usr/local/lib/overterm/egress.py

# Codex, verified before it is unpacked; root's, on every user's PATH.
RUN case "${TARGETARCH:-$(dpkg --print-architecture)}" in \
        arm64) triple=aarch64-unknown-linux-musl; sum="${CODEX_SHA256_ARM64}" ;; \
        amd64) triple=x86_64-unknown-linux-musl; sum="${CODEX_SHA256_AMD64}" ;; \
        *) echo "no Codex for this architecture" >&2; exit 1 ;; \
    esac \
    && curl -fsSL -o /tmp/codex.tar.gz "https://github.com/openai/codex/releases/download/rust-v${CODEX_VERSION}/codex-${triple}.tar.gz" \
    && echo "${sum}  /tmp/codex.tar.gz" | sha256sum -c - \
    && tar -xzf /tmp/codex.tar.gz -C /tmp "codex-${triple}" \
    && install -m 0755 "/tmp/codex-${triple}" /usr/local/bin/codex \
    && rm -f /tmp/codex.tar.gz "/tmp/codex-${triple}"

USER agent
WORKDIR /home/agent
ENV PATH=/home/agent/.local/bin:/home/agent/.local/share/mise/shims:${PATH}

# mise for the project's own tools (mise.toml, .tool-versions, .nvmrc…).
RUN curl -fsSL https://mise.run | sh

RUN curl -fsSL https://claude.ai/install.sh | bash -s "${CLAUDE_CODE_VERSION}"

# Claude Code's and Codex's folders, the agent's own: the repository's
# identity volumes are mounted here (CLAUDE_CONFIG_DIR and CODEX_HOME name
# them), and a new volume takes this
# folder's owner — without it the volume would be root's and /login could
# not be kept. Nothing of this Mac's ~/.claude or ~/.codex is ever copied in.
RUN mkdir -p /home/agent/.claude /home/agent/.codex && chmod 0700 /home/agent/.claude /home/agent/.codex

# Overterm mounts the worktree at its host path and works there; the
# container's own process only waits (`docker exec` brings the agent).
CMD ["sleep", "infinity"]
