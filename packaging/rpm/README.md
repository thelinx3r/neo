# RPM packages and repository

NeoSet is packaged for Fedora, RHEL and its rebuilds (AlmaLinux, Rocky Linux) and openSUSE as two
packages, built for x86_64 and aarch64:

| Package | Contents |
|---|---|
| `neoset` | the `neoset` command, the documentation, and the licenses of every crate built into the binaries |
| `neoset-studio` | NeoSet Studio, its desktop entry, icon and AppStream metadata; requires `neoset` |

Users add the repository once and get updates with their system updates. The instructions are in the
main [README](../../README.md#install-on-linux) and on the repository's page,
<https://thelinx3r.github.io/neo/>.

## Files

| File | What it is |
|---|---|
| `neoset.spec` | the spec: builds both binaries from the source and vendored-crate tarballs, offline |
| `make-sources.sh` | makes those tarballs and a spec with the version set, from the current commit |
| `licenses.py` | the `License:` tags (checked in CI) and `LICENSE.dependencies` with every crate's license files |
| `smoke-test.sh` | installs the packages on a distribution and runs both programs (CI) |
| `neoset.repo.in` | the dnf/zypper repository file, published with the repository |
| `RPM-GPG-KEY-neoset` | the public key the packages and the repository metadata are signed with |
| `../linux/` | desktop entry, AppStream metadata and icon (app id `com.linxen.neoset`, as the studio sets it) |
| `../site/index.html` | the repository's landing page |

## How a release is made

1. Set the version in the workspace `Cargo.toml` and add a `<release>` entry for it to
   `packaging/linux/com.linxen.neoset.metainfo.xml` (`make-sources.sh` refuses otherwise).
2. Tag the commit `vX.Y.Z` (or `vX.Y.Z-rc.N` for a release candidate, packaged as `X.Y.Z~rc.N`, which
   sorts before `X.Y.Z`) and push the tag. Without git: on GitHub, open Releases › Draft a new release,
   type the new tag `vX.Y.Z`, pick the branch, and publish. GitHub makes the tag, and step 3 fills in
   that release's title, notes and files.
3. **RPM packages** (`.github/workflows/rpm.yml`) builds the packages on AlmaLinux 9, so they run on every
   distribution with glibc 2.34 or newer; installs them and runs both programs on Fedora (x86_64 and
   ARM), AlmaLinux 9 and 10, openSUSE Tumbleweed and Leap 16; signs them; and attaches them, the source
   package and the source tarballs to a GitHub release.
4. **RPM repository** (`.github/workflows/rpm-repo.yml`) then rebuilds the repository on GitHub Pages
   from the signed packages of the latest eight releases, signs its metadata, publishes it, and installs
   from the live repository on Fedora, AlmaLinux and openSUSE to prove it works. It can also be run by
   hand (Actions › RPM repository › Run workflow), for example after changing the landing page.

Pull requests that touch packaging or dependencies run the build and install tests of step 3
without publishing anything.

## One-time setup (and for a fork)

- **GitHub Pages**: Settings › Pages › Source: **GitHub Actions**.
- **Signing key**: Settings › Secrets and variables › Actions › New repository secret, named
  `RPM_SIGNING_KEY`, holding the ASCII-armoured private key whose public half is `RPM-GPG-KEY-neoset`.
  Both workflows check that the two match before signing anything.

To replace the key (if the secret is ever lost or exposed): make a new one, commit its public half as
`RPM-GPG-KEY-neoset`, update the secret, and make a release. dnf and zypper then ask users to trust the
new key once, showing its fingerprint.

```sh
export GNUPGHOME=$(mktemp -d)
gpg --batch --pinentry-mode loopback --passphrase '' --quick-gen-key "LINXEN NeoSet packages" rsa4096 sign never
gpg --armor --export > packaging/rpm/RPM-GPG-KEY-neoset
gpg --armor --export-secret-keys     # the value of the RPM_SIGNING_KEY secret
```

## Building locally

```sh
cargo install cargo-vendor-filterer --locked
packaging/rpm/make-sources.sh 0.2.0 dist
mkdir -p ~/rpmbuild/SOURCES && cp dist/*.tar.xz ~/rpmbuild/SOURCES/
rpmbuild -ba dist/neoset.spec                       # with the distribution's Rust (1.95 or newer)
rpmbuild -ba --without system_rust dist/neoset.spec # with the Rust in PATH (rustup)
```
