#!/usr/bin/env bash
set -euo pipefail

tag=$1
commit=$2
: "${RELEASE_GPG_PRIVATE_KEY:?Missing release signing key}"
: "${RELEASE_GPG_PASSPHRASE:?Missing release signing passphrase}"

export GNUPGHOME
GNUPGHOME="$(mktemp -d)"
cleanup() {
  gpgconf --kill gpg-agent >/dev/null 2>&1 || true
  rm -rf "$GNUPGHOME"
}
trap cleanup EXIT
chmod 700 "$GNUPGHOME"
printf '%s' "$RELEASE_GPG_PRIVATE_KEY" | gpg --batch --import
fingerprint="$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1 == "sec" { key=1; next } key && $1 == "fpr" { print $10; exit }')"
test -n "$fingerprint"
cat > "$GNUPGHOME/git-gpg" <<'WRAPPER'
#!/usr/bin/env bash
exec gpg --batch --pinentry-mode loopback --passphrase-fd 3 "$@" 3<<<"$RELEASE_GPG_PASSPHRASE"
WRAPPER
chmod 700 "$GNUPGHOME/git-gpg"
git -c user.name='Hoang Tuan Dubora Release' \
    -c user.email='tuan@hoangtuan.dev' \
    -c user.signingkey="$fingerprint" \
    -c gpg.program="$GNUPGHOME/git-gpg" \
    tag -s "$tag" "$commit" -m "$tag"
git verify-tag "$tag"
git push origin "refs/tags/$tag"
