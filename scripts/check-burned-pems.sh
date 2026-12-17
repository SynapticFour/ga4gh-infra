#!/usr/bin/env bash
# Refuse local docker/secrets PEMs that match the keys committed in e669a58
# (removed from HEAD in 591739b; still public in git history). The hashes are
# listed here, so the check also works in a shallow clone or a source archive.
# Broker and visa-registry refuse the same keys by modulus, however re-encoded.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BURNED="
7d8e1354fcdecabb62f93cefb8a3dc60215513e799ba5df3a8b76c6b4cfba560
e548706c4744fcc3dc7932be1ded7dcae24cfd59b6114a779be1ecf1b51b23e9
2efa9ea8c1af9babd8402b96a1f54f5a1ec884459aad2d0a97374925a86785f4
"

sha256() {
  if command -v shasum >/dev/null 2>&1; then
    shasum -a 256 | awk '{print $1}'
  else
    sha256sum | awk '{print $1}'
  fi
}

failed=0
for path in "$ROOT"/docker/secrets/*.pem; do
  [[ -f "$path" ]] || continue
  if [[ "$BURNED" == *"$(sha256 <"$path")"* ]]; then
    echo "check-burned-pems: $(basename "$path") is a key from the public git history (burned). Delete $path and run make prepare-secrets." >&2
    failed=1
  fi
done

exit "$failed"
