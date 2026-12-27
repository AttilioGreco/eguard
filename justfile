version := `sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1`
target := `rustc -vV | sed -n 's/^host: //p'`

default:
    @just --list

fmt:
    cargo fmt --check

check:
    cargo check --locked

lint:
    cargo clippy --locked --all-targets -- -D warnings

test:
    cargo test --locked

build:
    cargo build --release --locked

run:
    cargo run --locked

verify: fmt check lint test

fedora-vendor:
    mkdir -p target/rpm
    cargo vendor --locked target/rpm/vendor > target/rpm/vendor-config.toml

fedora-source: fedora-vendor
    mkdir -p target/rpm/SOURCES target/rpm/source/eguard-{{version}}/.cargo
    cp Cargo.toml Cargo.lock LICENSE README.md target/rpm/source/eguard-{{version}}/
    cp -a src packaging target/rpm/source/eguard-{{version}}/
    cp -a target/rpm/vendor target/rpm/source/eguard-{{version}}/vendor
    printf '[source.crates-io]\nreplace-with = "vendored-sources"\n\n[source.vendored-sources]\ndirectory = "vendor"\n' > target/rpm/source/eguard-{{version}}/.cargo/config.toml
    tar -czf target/rpm/SOURCES/eguard-{{version}}.tar.gz -C target/rpm/source eguard-{{version}}

fedora-rpm: fedora-source
    mkdir -p target/rpm/BUILD target/rpm/BUILDROOT target/rpm/RPMS target/rpm/SPECS target/rpm/SRPMS
    cp packaging/fedora/eguard.spec target/rpm/SPECS/eguard.spec
    command -v rpmbuild >/dev/null || { echo 'rpmbuild is required (run this recipe on Fedora with RPM build tools installed)' >&2; exit 1; }
    rpmbuild -ba target/rpm/SPECS/eguard.spec --define "_topdir $PWD/target/rpm"

release-assets:
    cargo build --release --locked
    mkdir -p target/release-assets
    tar -czf target/release-assets/eguard-v{{version}}-{{target}}.tar.gz -C target/release eguard
    cd target/release-assets && sha256sum eguard-v{{version}}-{{target}}.tar.gz > SHA256SUMS

# Bump the version, verify, commit, tag and push: CI publishes the GitHub release.
release new_version:
    test -z "$(git status --porcelain)" || { echo 'working tree not clean' >&2; exit 1; }
    sed -i '0,/^version = ".*"/s//version = "{{new_version}}"/' Cargo.toml
    cargo update --workspace --quiet
    just verify
    git commit -am "release v{{new_version}}"
    git tag -a "v{{new_version}}" -m "v{{new_version}}"
    git push origin HEAD "v{{new_version}}"

# Publish eguard-bin to the AUR for the current version (run after the release workflow finished).
aur:
    gh release view "v{{version}}" --json assets --jq '.assets[].name' | grep -q x86_64
    test -d target/aur/.git || git clone ssh://aur@aur.archlinux.org/eguard-bin.git target/aur
    git -C target/aur config user.email "$(git config user.email)"
    ! git -C target/aur ls-remote --exit-code origin master >/dev/null || git -C target/aur pull --ff-only origin master
    sed -e 's/^pkgver=.*/pkgver={{version}}/' -e 's/^pkgrel=.*/pkgrel=1/' packaging/aur/PKGBUILD > target/aur/PKGBUILD
    cd target/aur && updpkgsums && makepkg --printsrcinfo > .SRCINFO && makepkg -f --noconfirm
    cd target/aur && git add PKGBUILD .SRCINFO && git commit -m "v{{version}}" && git push origin HEAD:master

# Nix needs no step: the flake builds from the tag (`nix build github:AttilioGreco/eguard/v<version>`).
# Full release: tag and push, wait for the GitHub release build, then publish to the AUR.
release-all new_version:
    just release {{new_version}}
    until gh run list --workflow release.yml --branch "v{{new_version}}" --json databaseId --jq '.[0].databaseId' | grep -q .; do sleep 5; done
    gh run watch --exit-status "$(gh run list --workflow release.yml --branch 'v{{new_version}}' --json databaseId --jq '.[0].databaseId')"
    just aur

nix-build:
    nix build .#eguard
