#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Fortress Flow installer (macOS + Linux)
#
# One-liner:
#   curl -fsSL https://raw.githubusercontent.com/conradBruchmann/fortress-flow/main/install.sh | bash
#
# Environment overrides:
#   FF_VERSION       release tag to install (default: latest)
#   FF_INSTALL_DIR   where to put the binary (default: /usr/local/bin,
#                    falls back to ~/.local/bin if /usr/local/bin isn't writable)
#   FF_SKIP_DEPS=1   skip the Ollama / Docker dependency checks
#   FF_NO_MODEL=1    skip the optional model pull prompt
# ---------------------------------------------------------------------------
set -euo pipefail

REPO="conradBruchmann/fortress-flow"
VERSION="${FF_VERSION:-latest}"
BIN_NAME="fortress-flow"
RECOMMENDED_MODEL="qwen3-coder:30b"
EMBED_MODEL="nomic-embed-text"

# ─── pretty printing ──────────────────────────────────────────────────────
if [ -t 1 ]; then
  BOLD=$'\033[1m'; DIM=$'\033[2m'; OK=$'\033[32m'; WARN=$'\033[33m'; ERR=$'\033[31m'; R=$'\033[0m'
else
  BOLD=""; DIM=""; OK=""; WARN=""; ERR=""; R=""
fi
say()  { printf '%s\n' "$*"; }
info() { printf '  %s\n' "$*"; }
ok()   { printf '  %s%s%s %s\n' "$OK" "✓" "$R" "$*"; }
warn() { printf '  %s%s%s %s\n' "$WARN" "!" "$R" "$*"; }
err()  { printf '  %s%s%s %s\n' "$ERR" "✗" "$R" "$*" >&2; }

# ─── 1. target triple ─────────────────────────────────────────────────────
say ""
say "${BOLD}Fortress Flow installer${R}"
say ""
say "${BOLD}[1/4] Detecting platform…${R}"

OS="$(uname -s)"
ARCH="$(uname -m)"
case "$OS-$ARCH" in
  Darwin-x86_64)   TARGET="x86_64-apple-darwin" ;;
  Darwin-arm64)    TARGET="aarch64-apple-darwin" ;;
  Linux-x86_64)    TARGET="x86_64-unknown-linux-gnu" ;;
  Linux-aarch64)   TARGET="aarch64-unknown-linux-gnu" ;;
  *)
    err "Unsupported platform: $OS $ARCH"
    err "Supported: macOS x86_64 / arm64, Linux x86_64 / aarch64."
    err "Windows: install via the Windows installer (not this script)."
    exit 1
    ;;
esac
ok "$TARGET"

# ─── 2. download + install ────────────────────────────────────────────────
say ""
say "${BOLD}[2/4] Downloading binary…${R}"

if [ "$VERSION" = "latest" ]; then
  REL_URL="https://github.com/$REPO/releases/latest/download"
else
  REL_URL="https://github.com/$REPO/releases/download/$VERSION"
fi
ASSET="fortress-flow-$TARGET.tar.gz"
URL="$REL_URL/$ASSET"
info "$URL"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
if ! curl -fsSL "$URL" -o "$TMP/$ASSET"; then
  err "Download failed. Check the release exists: https://github.com/$REPO/releases"
  exit 1
fi
tar -xzf "$TMP/$ASSET" -C "$TMP"

# Pick install dir. Prefer the user's override, then /usr/local/bin if
# writable, else ~/.local/bin. Never sudo implicitly.
if [ -n "${FF_INSTALL_DIR:-}" ]; then
  INSTALL_DIR="$FF_INSTALL_DIR"
elif [ -w "/usr/local/bin" ]; then
  INSTALL_DIR="/usr/local/bin"
else
  INSTALL_DIR="$HOME/.local/bin"
  mkdir -p "$INSTALL_DIR"
fi

install -m 0755 "$TMP/$BIN_NAME" "$INSTALL_DIR/$BIN_NAME" 2>/dev/null || {
  err "Could not write to $INSTALL_DIR."
  err "Either re-run with sudo, or set FF_INSTALL_DIR=/some/writable/path."
  exit 1
}
ok "installed to $INSTALL_DIR/$BIN_NAME"

case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) warn "$INSTALL_DIR is not on PATH — add it to your shell profile." ;;
esac

# ─── 3. dependency checks ─────────────────────────────────────────────────
if [ "${FF_SKIP_DEPS:-0}" = "1" ]; then
  say ""
  say "${BOLD}[3/4] Skipping dependency checks (FF_SKIP_DEPS=1).${R}"
else
  say ""
  say "${BOLD}[3/4] Checking dependencies…${R}"

  # Ollama — required for the LLM planner and LLM nodes.
  if command -v ollama >/dev/null 2>&1; then
    ok "ollama: $(ollama --version 2>/dev/null | head -1)"
  else
    warn "ollama not found"
    info "Install with the official script:"
    info "  curl -fsSL https://ollama.com/install.sh | sh"
    info "Or see https://ollama.com for Mac/Linux/Windows packages."
    printf "  Install now? [y/N] "
    read -r reply
    if [ "$reply" = "y" ] || [ "$reply" = "Y" ]; then
      curl -fsSL https://ollama.com/install.sh | sh
    fi
  fi

  # Models — only if Ollama is available and the daemon is reachable.
  if [ "${FF_NO_MODEL:-0}" = "0" ] && command -v ollama >/dev/null 2>&1; then
    if ollama list >/dev/null 2>&1; then
      if ollama list | awk 'NR>1{print $1}' | grep -q "^$RECOMMENDED_MODEL$"; then
        ok "model $RECOMMENDED_MODEL already pulled"
      else
        warn "recommended model $RECOMMENDED_MODEL not pulled (~17 GB)"
        printf "  Pull $RECOMMENDED_MODEL now? [y/N] "
        read -r reply
        if [ "$reply" = "y" ] || [ "$reply" = "Y" ]; then
          ollama pull "$RECOMMENDED_MODEL"
        fi
      fi
      if ollama list | awk 'NR>1{print $1}' | grep -q "^$EMBED_MODEL"; then
        ok "embedding model $EMBED_MODEL already pulled"
      else
        warn "embedding model $EMBED_MODEL not pulled (for RAG workflows, ~270 MB)"
        printf "  Pull $EMBED_MODEL now? [y/N] "
        read -r reply
        if [ "$reply" = "y" ] || [ "$reply" = "Y" ]; then
          ollama pull "$EMBED_MODEL"
        fi
      fi
    else
      warn "ollama daemon unreachable (ollama serve not running?)"
      info "Start it with: ollama serve &"
    fi
  fi

  # Docker — optional, only needed for shell.exec nodes.
  if command -v docker >/dev/null 2>&1; then
    ok "docker: $(docker --version 2>/dev/null)"
  else
    warn "docker not found (optional — only needed for shell.exec nodes)"
    info "See https://docs.docker.com/get-docker/ for installation."
  fi

  # Port check — 27489 must be free.
  if command -v lsof >/dev/null 2>&1 && lsof -iTCP:27489 -sTCP:LISTEN -n 2>/dev/null | grep -q LISTEN; then
    warn "something is already listening on port 27489"
    info "Either stop it, or run with FORTRESS_FLOW_BIND=127.0.0.1:<other-port>"
  fi
fi

# ─── 4. first run ─────────────────────────────────────────────────────────
say ""
say "${BOLD}[4/4] Next steps${R}"
info "Start the server:"
info "  $INSTALL_DIR/$BIN_NAME"
info "Then open ${DIM}http://127.0.0.1:27489${R} in your browser."
info ""
info "The welcome overlay will walk you through three paths: LLM planner,"
info "example gallery, or docs. Pick whichever fits your style."
say ""
ok  "installation complete"
say ""
