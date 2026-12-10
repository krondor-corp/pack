#!/bin/sh
# pack install script
# Usage: curl -fsSL https://raw.githubusercontent.com/krondor-corp/pack/main/install.sh | sh
#        curl -fsSL ... | sh -s -- --version 0.1.9
set -eu

REPO="krondor-corp/pack"
INSTALL_DIR="${PACK_INSTALL_DIR:-$HOME/.local/bin}"

# Parse arguments
VERSION=""
while [ $# -gt 0 ]; do
  case "$1" in
    --version)
      VERSION="$2"
      shift 2
      ;;
    --version=*)
      VERSION="${1#--version=}"
      shift
      ;;
    --help|-h)
      echo "Usage: install.sh [OPTIONS]"
      echo ""
      echo "Install or update the pack CLI from GitHub releases."
      echo ""
      echo "Options:"
      echo "  --version VERSION  Install a specific version (default: latest)"
      echo ""
      echo "Environment:"
      echo "  PACK_INSTALL_DIR   Installation directory (default: ~/.local/bin)"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

# Detect OS
detect_os() {
  case "$(uname -s)" in
    Darwin) echo "darwin" ;;
    Linux)  echo "linux" ;;
    *)
      echo "Unsupported OS: $(uname -s)" >&2
      exit 1
      ;;
  esac
}

# Detect architecture
detect_arch() {
  case "$(uname -m)" in
    arm64|aarch64) echo "arm64" ;;
    x86_64|amd64)  echo "x64" ;;
    *)
      echo "Unsupported architecture: $(uname -m)" >&2
      exit 1
      ;;
  esac
}

OS="$(detect_os)"
ARCH="$(detect_arch)"

echo "Detected platform: ${OS}/${ARCH}"

# Resolve version: the newest pack-v* release (pack-api-v* tags carry no
# GitHub Release, but filter on the prefix anyway).
if [ -z "$VERSION" ]; then
  echo "Fetching latest version..."
  VERSION=$(curl -fsSL "https://api.github.com/repos/${REPO}/releases" \
    | grep -o '"tag_name": *"pack-v[^"]*"' \
    | head -1 \
    | sed 's/.*"pack-v\([^"]*\)".*/\1/')

  if [ -z "$VERSION" ]; then
    echo "Error: Could not determine latest version." >&2
    echo "Check https://github.com/${REPO}/releases for available versions." >&2
    exit 1
  fi
fi

echo "Installing pack v${VERSION}..."

ARTIFACT="pack-${OS}-${ARCH}-${VERSION}"
URL="https://github.com/${REPO}/releases/download/pack-v${VERSION}/${ARTIFACT}"

# Download binary
TMPDIR=$(mktemp -d)
trap 'rm -rf "$TMPDIR"' EXIT

echo "Downloading ${URL}..."
if ! curl -fSL --progress-bar -o "${TMPDIR}/pack" "$URL"; then
  echo "Error: Download failed." >&2
  echo "Check that version ${VERSION} exists at:" >&2
  echo "  https://github.com/${REPO}/releases/tag/pack-v${VERSION}" >&2
  exit 1
fi

chmod +x "${TMPDIR}/pack"

# Install
mkdir -p "$INSTALL_DIR"
mv "${TMPDIR}/pack" "${INSTALL_DIR}/pack"

echo "Installed pack to ${INSTALL_DIR}/pack"

# Check PATH
case ":${PATH}:" in
  *":${INSTALL_DIR}:"*)
    ;;
  *)
    echo ""
    echo "Add ${INSTALL_DIR} to your PATH:"
    echo ""
    echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
    echo ""
    echo "Add the above line to your shell profile (~/.bashrc, ~/.zshrc, etc.)"
    ;;
esac

echo ""
echo "Run 'pack --help' to get started."
