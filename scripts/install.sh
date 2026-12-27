#!/bin/sh
# Standalone POSIX installer for assay (zero npm, Node.js, or Python runtime).
# Supports linux-x64, linux-arm64, and darwin-arm64.
set -eu

ASSAY_REPO="${ASSAY_REPO:-gustavo-meilus/assay-ai}"
ASSAY_INSTALL_DIR="${ASSAY_INSTALL_DIR:-$HOME/.local/bin}"
ASSAY_VERSION="${ASSAY_VERSION:-latest}"
DRY_RUN=0
TMP_DIR=""
STAGE_FILE=""

usage() {
  cat <<'EOF'
Usage: install.sh [OPTIONS]

Install the standalone assay binary from GitHub Releases with SHA-256 verification.

Options:
  --version <ver>      Release version or tag (default: latest; e.g. 0.1.0 or v0.1.0)
  --install-dir <dir>  Target install directory (default: ~/.local/bin)
  --repo <org/repo>    GitHub repository slug (default: gustavo-meilus/assay-ai)
  --dry-run            Print resolved download URLs and install plan without modifying disk
  -h, --help           Show this help message and exit
EOF
}

die() {
  printf 'assay install error: %s\n' "$1" >&2
  exit 1
}

cleanup() {
  rc=$?
  if [ -n "$STAGE_FILE" ] && [ -f "$STAGE_FILE" ]; then
    rm -f "$STAGE_FILE"
  fi
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
  exit "$rc"
}

detect_platform() {
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os" in
    Linux) os_label="linux" ;;
    Darwin) os_label="darwin" ;;
    *) die "unsupported operating system: $os" ;;
  esac
  case "$arch" in
    x86_64|amd64) arch_label="x64" ;;
    aarch64|arm64) arch_label="arm64" ;;
    *) die "unsupported architecture: $arch" ;;
  esac
  platform="${os_label}-${arch_label}"
  case "$platform" in
    linux-x64|linux-arm64|darwin-arm64)
      printf '%s\n' "$platform"
      ;;
    *)
      die "unsupported release platform: $platform (published: linux-x64, linux-arm64, darwin-arm64)"
      ;;
  esac
}

normalize_tag() {
  ver="$1"
  if [ "$ver" = "latest" ]; then
    printf 'latest\n'
    return
  fi
  case "$ver" in
    v*) printf '%s\n' "$ver" ;;
    *) printf 'v%s\n' "$ver" ;;
  esac
}

fetch_file() {
  url="$1"
  dest="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$url" -o "$dest"
    return
  fi
  if command -v wget >/dev/null 2>&1; then
    wget -qO "$dest" "$url"
    return
  fi
  die "neither curl nor wget is available"
}

compute_sha256() {
  file_path="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file_path" | awk '{print $1}'
    return
  fi
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file_path" | awk '{print $1}'
    return
  fi
  if command -v openssl >/dev/null 2>&1; then
    openssl dgst -sha256 "$file_path" | awk '{print $NF}'
    return
  fi
  die "no SHA-256 tool found (install sha256sum, shasum, or openssl)"
}

parse_args() {
  while [ "$#" -gt 0 ]; do
    case "$1" in
      --version)
        [ "$#" -ge 2 ] || die "missing value for --version"
        ASSAY_VERSION="$2"
        shift 2
        ;;
      --version=*)
        ASSAY_VERSION="${1#--version=}"
        shift
        ;;
      --install-dir)
        [ "$#" -ge 2 ] || die "missing value for --install-dir"
        ASSAY_INSTALL_DIR="$2"
        shift 2
        ;;
      --install-dir=*)
        ASSAY_INSTALL_DIR="${1#--install-dir=}"
        shift
        ;;
      --repo)
        [ "$#" -ge 2 ] || die "missing value for --repo"
        ASSAY_REPO="$2"
        shift 2
        ;;
      --repo=*)
        ASSAY_REPO="${1#--repo=}"
        shift
        ;;
      --dry-run)
        DRY_RUN=1
        shift
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        die "unknown option: $1 (use --help for usage)"
        ;;
    esac
  done
}

main() {
  parse_args "$@"
  [ -n "$ASSAY_REPO" ] || die "--repo must not be empty"
  [ -n "$ASSAY_INSTALL_DIR" ] || die "--install-dir must not be empty"
  [ -n "$ASSAY_VERSION" ] || die "--version must not be empty"

  platform="$(detect_platform)"
  tag="$(normalize_tag "$ASSAY_VERSION")"
  install_path="${ASSAY_INSTALL_DIR%/}/assay"

  if [ "$tag" = "latest" ]; then
    base_url="https://github.com/${ASSAY_REPO}/releases/latest/download"
    archive_display="assay-<latest>-${platform}.tar.gz"
    archive_url="${base_url}/${archive_display}"
  else
    base_url="https://github.com/${ASSAY_REPO}/releases/download/${tag}"
    archive_display="assay-${tag}-${platform}.tar.gz"
    archive_url="${base_url}/${archive_display}"
  fi
  checksums_url="${base_url}/SHA256SUMS.txt"

  if [ "$DRY_RUN" -eq 1 ]; then
    printf 'repo: %s\n' "$ASSAY_REPO"
    printf 'platform: %s\n' "$platform"
    printf 'version: %s\n' "$tag"
    printf 'checksums_url: %s\n' "$checksums_url"
    printf 'archive_url: %s\n' "$archive_url"
    printf 'install_path: %s\n' "$install_path"
    exit 0
  fi

  TMP_DIR="$(mktemp -d)"
  trap cleanup EXIT INT TERM

  checksums_file="${TMP_DIR}/SHA256SUMS.txt"
  printf 'Fetching checksums from %s\n' "$checksums_url"
  fetch_file "$checksums_url" "$checksums_file"

  if [ "$tag" = "latest" ]; then
    match_line="$(grep -E "  assay-[^ /]+-${platform}\\.tar\\.gz\$" "$checksums_file" | head -n 1 || true)"
  else
    match_line="$(grep -F "  ${archive_display}" "$checksums_file" | head -n 1 || true)"
  fi
  [ -n "$match_line" ] || die "checksum entry not found for platform ${platform} in SHA256SUMS.txt"

  expected_sha="$(printf '%s\n' "$match_line" | awk '{print $1}')"
  archive_name="$(printf '%s\n' "$match_line" | awk '{print $2}')"
  archive_url="${base_url}/${archive_name}"
  archive_file="${TMP_DIR}/${archive_name}"

  printf 'Downloading %s\n' "$archive_url"
  fetch_file "$archive_url" "$archive_file"

  actual_sha="$(compute_sha256 "$archive_file")"
  if [ "$actual_sha" != "$expected_sha" ]; then
    die "SHA-256 mismatch for ${archive_name}: expected ${expected_sha}, got ${actual_sha}"
  fi

  extract_dir="${TMP_DIR}/extract"
  mkdir -p "$extract_dir"
  tar -xzf "$archive_file" -C "$extract_dir"
  [ -f "${extract_dir}/assay" ] || die "archive ${archive_name} did not contain binary 'assay'"

  mkdir -p "$ASSAY_INSTALL_DIR"
  STAGE_FILE="${ASSAY_INSTALL_DIR%/}/.assay.tmp.$$"
  cp "${extract_dir}/assay" "$STAGE_FILE"
  chmod 0755 "$STAGE_FILE"
  mv -f "$STAGE_FILE" "$install_path"
  STAGE_FILE=""

  printf 'Installed assay to %s (SHA-256 verified: %s)\n' "$install_path" "$actual_sha"
  case ":$PATH:" in
    *":${ASSAY_INSTALL_DIR%/}:"*) ;;
    *)
      printf 'Note: add %s to your PATH to invoke assay directly.\n' "${ASSAY_INSTALL_DIR%/}"
      ;;
  esac
}

main "$@"
