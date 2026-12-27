# Publishing the RMP libraries

`.github/workflows/rmp-publish.yml` builds and publishes rata's libraries
for other languages, all with one version:

| Package | Where |
|---|---|
| rata-dev for C and C++ (`librata`, from `dev/c`) | archives `rata-dev-X.Y.Z-TARGET` for 8 targets (Linux with glibc and with musl, macOS, Windows) on a GitHub Release `rmp-vX.Y.Z`, with `SHA256SUMS` and build attestations; the musl ones are built in Alpine with `docker run` |
| `rata-dev` (C, C++) | a Homebrew formula in the tap, for the macOS and Linux (glibc) archives |
| `rata-dev` (Python, from `dev/python`; imported as `rata`) | PyPI: an abi3 wheel (every Python from 3.10) for each of 8 targets (Linux x86-64 and ARM64 as manylinux 2.28 and musllinux 1.2, macOS x86-64 and arm64, Windows x86-64 and ARM64), built by maturin, and an sdist |
| `rata-dev` (Node, from `dev/js`; the browser's RMP client is in it too) | npm: one package holding the native addon for 8 targets (Linux x86-64 and ARM64 with glibc and with musl, macOS x86-64 and arm64, Windows x86-64 and ARM64), each built and tried on its own runner (the musl ones in Alpine with `docker run`), then packed together and checked |
| `rata-dev` (Java, from `dev/java`), group `io.github.OWNER` | Maven Central: one jar holding the JNI library for 8 targets (as for Node), each built and tried on its own runner (the musl ones in Alpine with `docker run`), then put in one jar and checked (all 8 in it, its size, and the jar tried as a module), with a sources jar and a javadoc jar |

Rust users get RMP from the `rata` crate (feature `rmp`), released with
rata itself (see CLAUDE.md, "Releasing").

## Releasing

1. `rmp/set-version.sh X.Y.Z`, commit, push to `main`, and wait for CI.
2. Optional: run the workflow by hand (Actions → Publish RMP libraries →
   Run workflow). It builds every package and keeps them as artifacts, and
   publishes nothing.
3. `git tag -a rmp-vX.Y.Z -m "RMP libraries X.Y.Z" && git push origin rmp-vX.Y.Z`
4. Afterwards, run `scripts/check-install.sh`: rata's install links must
   still work (they use GitHub's latest release, which must stay rata's).

The tag must match the packages' version. Each destination publishes as
soon as its own package is built: the GitHub Release once all eight C builds
are done, PyPI once all eight wheels and the sdist are, npm once all
eight Node builds and the package made from them are, and Maven Central
once all eight Java builds and the jar made from them are. A version
already published is skipped, so after a partial failure the whole
workflow can be re-run. The library releases are never marked "Latest" on GitHub: rata's
installers are downloaded from `releases/latest`, so that must stay a rata
release. A tag's workflow runs from the tagged commit, so a
fix to the workflow itself needs the tag moved (or a new version).

## One-time setup

`OWNER` below is the GitHub user or organization that owns the repository
(the packages' metadata names it too: `repository` and `homepage` in
`package.json`, `pyproject.toml`, and `Cargo.toml`, and `groupId` and
`rata.repository` in `pom.xml`).

**GitHub environments.** In the repository's Settings → Environments,
create `pypi`, `npm`, and `maven-central`, each with a deployment rule
allowing only tags matching `rmp-v*`.

**PyPI** (no stored token). Python's package is `rata-dev`, a new
project (up to 0.0.6 it was the pure-Python `rata-rmp`, which is no longer
published). Before the first release that has it, add a pending trusted
publisher for it, so the workflow's first upload creates the project:

1. Sign in to pypi.org with the account that owns `rata-rmp`.
2. Open Your account → Publishing (`https://pypi.org/manage/account/publishing/`).
3. Under "Add a new pending publisher", on the GitHub tab, fill in:
   PyPI Project Name `rata-dev`; Owner `OWNER`; Repository name `rata`;
   Workflow name `rmp-publish.yml`; Environment name `pypi`. Add it.
4. Push the release tag soon: a pending publisher doesn't reserve the
   name, and someone else could register `rata-dev` first (it was free
   when this was written). The first `rmp-v*` tag's `pypi` job creates the
   project; the pending publisher then becomes the project's trusted
   publisher.

The `pypi` environment's tag rule (below) stays as it is. `rata-rmp`'s own
trusted publisher can stay, or be removed; its last release stays
installable. Optionally, edit `rata-rmp`'s description on PyPI to point to
`rata-dev`.

**npm** (no stored token after the first release). Node's package is
`rata-dev`, a new package (up to 0.0.6 it was the pure-JavaScript
`rata-rmp`, which is no longer published). Trusted publishing can't create
a package, so its first version is published by hand, from the tarball
the workflow builds (so it has all eight native libraries):

1. Run the workflow by hand on `main` (Actions → Publish RMP libraries →
   Run workflow, or `gh workflow run rmp-publish.yml --ref main`), after
   `rmp/set-version.sh X.Y.Z` is pushed. It builds every package and
   publishes nothing.
2. Download the npm package from that run and look at it (its `js-build`
   job's log lists the eight binaries and the package's size):

   ```sh
   gh run download RUN_ID --name javascript --dir npm-first
   tar tzf npm-first/rata-dev-X.Y.Z.tgz
   ```

3. Publish it (npm asks for your password and one-time code):

   ```sh
   npm login
   npm publish --access public npm-first/rata-dev-X.Y.Z.tgz
   ```

4. On npmjs.com, open `rata-dev` → Settings → Trusted Publisher, and add
   GitHub Actions: user `OWNER`, repository `rata`, workflow
   `rmp-publish.yml`, environment `npm`. Allow direct `npm publish` (new
   configurations may otherwise only allow staged publishing). Publish
   through the workflow within two days, or the configuration expires.
5. Push the `rmp-vX.Y.Z` tag as usual. Its `npm` job finds X.Y.Z already
   on npm and skips it; every later version is published by the workflow,
   with provenance.

X.Y.Z is then taken for good: npm never accepts a version twice (even
after an unpublish), so if the hand-published package turns out wrong, the
fix is a new version. If `rata-dev` was taken on npm meanwhile (it was free
when this was written), the package needs another name in
`dev/js/package.json`, the workflow, and the book. Optionally, mark the old
package: `npm deprecate rata-rmp "replaced by rata-dev"`, and remove
`rata-rmp`'s trusted publisher.

**Maven Central** (stored credentials). Java's package is `rata-dev`, a
new artifact in the same namespace (up to 0.0.6 it was the pure-Java
`rata-rmp`, which is no longer published). A verified namespace takes any
new artifact, so nothing more is needed for it; the steps below are the
namespace's own setup, already done for `rata-rmp`.

1. Sign in to central.sonatype.com with GitHub as `OWNER`; the namespace
   `io.github.OWNER` is verified from the GitHub account. It must match
   `groupId` in `dev/java/pom.xml`.
2. Generate a user token (Account → Generate User Token) and store its two
   parts as the `maven-central` environment's secrets `CENTRAL_USERNAME`
   and `CENTRAL_PASSWORD`.
3. Make a signing key and publish its public half, which Central checks
   signatures against (it can take up to an hour to appear):

   ```sh
   gpg --quick-generate-key "Mark Kim (rata-dev releases)" rsa4096 sign 5y
   gpg --list-secret-keys --keyid-format long     # the KEYID follows rsa4096/
   gpg --keyserver keyserver.ubuntu.com --send-keys KEYID
   ```

   RSA is the safe choice; the current key is Ed25519, which is expected to
   work but unconfirmed until the first release.
4. Store the key and its passphrase as the `maven-central` environment's
   secrets `MAVEN_GPG_PRIVATE_KEY` and `MAVEN_GPG_PASSPHRASE`. In your own
   terminal (the key is piped, never shown):

   ```sh
   R="--env maven-central"     # run inside the repository
   gpg --armor --export-secret-keys KEYID | gh secret set MAVEN_GPG_PRIVATE_KEY $R
   gh secret set MAVEN_GPG_PASSPHRASE $R     # prompts; input is hidden
   ```

   Keep a backup of the private key; future releases should use the same
   key.

`mvn -P release deploy` (the `maven` job) first checks that all eight
native libraries are in `dev/java/natives` (the `maven-enforcer-plugin`
in the release profile), so a jar missing one can't be published. The
jar is large (every platform's library); `rata-rmp`'s releases stay on
Central, and its page there can't be edited.

**GitHub Release.** Nothing to set up: the workflow uses its own token.
Anyone can check an archive came from this workflow with
`gh attestation verify FILE --repo OWNER/rata`.

**Homebrew.** Nothing more to set up: the `homebrew` job pushes
`Formula/rata-dev.rb` to `OWNER/homebrew-tap` with the repository
secret `HOMEBREW_TAP_TOKEN`, the same one rata's own release uses (a
fine-grained token with write access to the tap's contents; if it
expires, this job fails). `dev/c/homebrew-formula.sh` writes the formula;
CI's macOS libraries job installs it with brew from a local tap and runs
its test.
