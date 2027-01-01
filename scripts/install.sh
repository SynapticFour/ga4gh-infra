#!/usr/bin/env bash
# Install the ga4gh-infra all-in-one binary and default native configuration.
#
#   curl -fsSL https://raw.githubusercontent.com/<org>/ga4gh-infra/main/scripts/install.sh | bash
#
# Environment:
#   GA4GH_INFRA_REPO   GitHub repo (default: SynapticFour/ga4gh-infra)
#   GA4GH_INFRA_VERSION  Release tag version without v prefix (default: latest)
#   GA4GH_INFRA_INSTALL_DIR  Binary install directory (default: ~/.local/bin)
#   GA4GH_INFRA_REF          Branch or commit for the configuration template (default: main)
#   GA4GH_INFRA_CONFIG_DIR   Config directory (default: ~/.config/ga4gh-infra)

if [ -z "${BASH_VERSION:-}" ]; then
    echo "install.sh: this script needs bash: curl -fsSL <address> | bash" >&2
    exit 1
fi
set -euo pipefail

REPO="${GA4GH_INFRA_REPO:-SynapticFour/ga4gh-infra}"
VERSION="${GA4GH_INFRA_VERSION:-}"
INSTALL_DIR="${GA4GH_INFRA_INSTALL_DIR:-${HOME}/.local/bin}"
CONFIG_DIR="${GA4GH_INFRA_CONFIG_DIR:-${HOME}/.config/ga4gh-infra}"
RAW_BASE="https://raw.githubusercontent.com/${REPO}/${GA4GH_INFRA_REF:-main}"

log() {
    printf '==> %s\n' "$*"
}

err() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || err "required command not found: $1"
}

file_sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        err "required command not found: sha256sum or shasum"
    fi
}

detect_target() {
    local os arch
    os="$(uname -s)"
    arch="$(uname -m)"
    case "${os}" in
        Linux) os=unknown-linux-gnu ;;
        Darwin) os=apple-darwin ;;
        *) err "unsupported OS: ${os}" ;;
    esac
    case "${arch}" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        armv7l | armv6l) arch=armv7 ;;
        armv7) arch=armv7 ;;
        *) err "unsupported architecture: ${arch} (supported: x86_64, aarch64/arm64, armv7l for Raspberry Pi)" ;;
    esac
    case "${arch}" in
        x86_64 | aarch64) printf '%s-%s\n' "${arch}" "${os}" ;;
        armv7) printf 'armv7-unknown-linux-gnueabihf\n' ;;
    esac
}

resolve_version() {
    if [ -n "${VERSION}" ]; then
        printf 'ga4gh-infra-v%s\n' "${VERSION}"
        return
    fi
    # The page and not the API: the API answers 60 questions an hour for everybody behind one address.
    curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest" | sed 's|.*/||'
}

download_binary() {
    local tag="$1"
    local target="$2"
    local asset="ga4gh-infra-${target}"
    local url="https://github.com/${REPO}/releases/download/${tag}/${asset}.tar.gz"
    local checksum_url="${url}.sha256"
    local expected actual
    # Not local: the trap runs after this function has ended.
    tmp="$(mktemp -d)"
    trap 'rm -rf "${tmp}"' EXIT

    case "${tag}" in
        ga4gh-infra-v0.1.0 | v0.1.0)
            err "refusing ${tag}: that release is unsigned and contains known authentication flaws. Install a later tagged release."
            ;;
    esac

    log "Downloading ${asset} from ${tag}"
    curl -fsSL "${url}" -o "${tmp}/archive.tar.gz"
    if ! curl -fsSL "${checksum_url}" -o "${tmp}/archive.tar.gz.sha256"; then
        err "release ${tag} has no SHA-256 checksum asset; refusing unsigned install"
    fi

    expected="$(awk '{print $1}' "${tmp}/archive.tar.gz.sha256" | head -n1 | tr 'A-F' 'a-f')"
    actual="$(file_sha256 "${tmp}/archive.tar.gz" | tr 'A-F' 'a-f')"
    [ -n "${expected}" ] || err "checksum file for ${tag} is empty"
    [ "${expected}" = "${actual}" ] || err "SHA-256 mismatch for ${asset} (expected ${expected}, got ${actual})"

    tar -xzf "${tmp}/archive.tar.gz" -C "${tmp}"
    mkdir -p "${INSTALL_DIR}"
    install -m 755 "${tmp}/${asset}" "${INSTALL_DIR}/ga4gh-infra"
}

secret() { od -An -N32 -tx1 /dev/urandom | tr -d ' \n'; }

write_config() {
    mkdir -p "${CONFIG_DIR}/secrets" "${CONFIG_DIR}/data"
    chmod 700 "${CONFIG_DIR}"

    if [ ! -f "${CONFIG_DIR}/all-in-one.toml" ]; then
        log "Writing ${CONFIG_DIR}/all-in-one.toml"
        curl -fsSL "${RAW_BASE}/config/all-in-one.africa.toml.example" \
            | sed "s|{{CONFIG_DIR}}|${CONFIG_DIR}|g" \
            > "${CONFIG_DIR}/all-in-one.toml"
    else
        log "Keeping existing ${CONFIG_DIR}/all-in-one.toml"
    fi

    if [ ! -f "${CONFIG_DIR}/env" ]; then
        log "Writing ${CONFIG_DIR}/env with new secrets"
        (
            umask 077
            echo "# Secrets of this installation, made by install.sh. Do not share."
            for name in BROKER_COOKIE_SECRET MOCK_IDP_CLIENT_SECRET REGISTRY_BOOTSTRAP_API_KEY \
                ADS_DAC_API_KEY SERVICE_REGISTRY_REGISTRATION_KEY AGREEMENT_REGISTRATION_KEY; do
                echo "export ${name}=$(secret)"
            done
        ) > "${CONFIG_DIR}/env"
        chmod 600 "${CONFIG_DIR}/env"
    fi
}

generate_keys() {
    log "Generating signing keys (when missing)"
    "${INSTALL_DIR}/ga4gh-infra" keygen --output-dir "${CONFIG_DIR}/secrets"
    [ -f "${CONFIG_DIR}/secrets/mock_idp_rs256.pem" ] ||
        "${INSTALL_DIR}/ga4gh-infra" keygen --output "${CONFIG_DIR}/secrets/mock_idp_rs256.pem"
}

main() {
    need_cmd curl
    need_cmd tar
    need_cmd install
    need_cmd sed

    local tag target
    tag="$(resolve_version)"
    [ -n "${tag}" ] || err "could not resolve latest ga4gh-infra release tag"
    target="$(detect_target)"

    download_binary "${tag}" "${target}"
    write_config
    generate_keys

    cat <<EOF

ga4gh-infra installed to ${INSTALL_DIR}/ga4gh-infra
Configuration directory: ${CONFIG_DIR}

Start it:
  source ${CONFIG_DIR}/env
  ${INSTALL_DIR}/ga4gh-infra all-in-one --africa --config ${CONFIG_DIR}/all-in-one.toml

Sign in:  http://localhost:8180/login   (this computer only)
A built-in demo identity provider signs everybody in as the same person. For real people,
name your own in all-in-one.toml: [[broker.upstream_idps]], and embedded_mock_idp = false.

EOF
}

main "$@"
