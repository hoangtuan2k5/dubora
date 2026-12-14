# Windows release automation

A push to `main` builds the Windows x64 package. After the build
succeeds, the workflow reads the latest numbered version in `CHANGELOG.md`.
If that version has no tag, the workflow signs and pushes the tag, verifies its
GitHub signature, and publishes the artifacts. It includes the Vietnamese notes
from `docs/releases/v<version>.md` and the matching changelog section.

To prepare a release, update the version in `Cargo.toml`, `Cargo.lock`,
`apps/desktop/package.json`, `apps/desktop/package-lock.json`, and
`apps/desktop/src-tauri/tauri.conf.json`; add the dated changelog section and
Vietnamese release notes. The workflow rejects mismatched versions. Changes
under `Chưa phát hành` do not create a release. A version tagged on a different
commit is skipped; change the version instead of moving its tag.

The workflow requires the repository Actions secrets `RELEASE_GPG_PRIVATE_KEY`
and `RELEASE_GPG_PASSPHRASE`. The public key must be registered and verified by
GitHub. Rotate the signing key before it expires. A failed signing or
verification step stops publication; rerun the failed push workflow when the
cause is fixed, provided its commit is still `main`. The workflow can resume a
matching signed tag if it was created before publication failed.

A manually pushed signed version tag still builds and publishes a release.
Manual workflow dispatch builds artifacts only. The release job depends on the
Windows build; the separate `Test` workflow is not a release dependency.

Push a `ci/` branch or run `gh workflow run Test --ref <branch>` to run the
Python, Rust, frontend and browser tests and build the Linux CLI on GitHub
Actions. Manual dispatch is available after the workflow is on the default branch. Run
`gh workflow run "Build Windows" --ref <branch>` to build the Windows installer
there. Both workflows use the pushed branch; manual runs do not publish releases.
