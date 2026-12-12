#!/usr/bin/env bash
set -euo pipefail

export LC_ALL=C
export TZ=UTC
umask 022

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

cd "$ROOT"

test -z "$(git status --porcelain)" || {
    echo "Refusing dirty source tree" >&2
    exit 1
}

VERSION="1.0.0"
ARCH="$(dpkg --print-architecture)"
COMMIT="$(git rev-parse HEAD)"

export SOURCE_DATE_EPOCH
SOURCE_DATE_EPOCH="$(git log -1 --format=%ct)"

OUT="${1:-$ROOT/dist}"

mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"

WORK="$(mktemp -d)"
trap 'rm -rf -- "$WORK"' EXIT

mkdir "$WORK/source"

git archive "$COMMIT" |
    tar -xf - -C "$WORK/source"

export CARGO_TARGET_DIR="$WORK/target"
export CARGO_INCREMENTAL=0

export RUSTFLAGS="--remap-path-prefix=$WORK=/catcopy-build --remap-path-prefix=$HOME/.cargo=/cargo"

echo "===== CATCOPY NATIVE DEBIAN BUILD ====="
echo "Version: $VERSION"
echo "Architecture: $ARCH"
echo "Source: $COMMIT"

cd "$WORK/source"

cargo build \
    --offline \
    --locked \
    --release \
    -p catcopy-cli \
    -p catcopy-x11 \
    -p catcopy-wayland

mkdir "$WORK/binaries"

for executable in \
    catcopy-native \
    catcopy-x11 \
    catcopy-wayland
do
    install -m755 \
        "$CARGO_TARGET_DIR/release/$executable" \
        "$WORK/binaries/$executable"

    strip --strip-unneeded \
        "$WORK/binaries/$executable"

    "$WORK/binaries/$executable" --version
done

# Derive actual runtime symbol dependencies using
# Debian tooling instead of guessing a libc version.
mkdir -p "$WORK/dependencies/debian"

cat > "$WORK/dependencies/debian/control" <<'CONTROL'
Source: catcopy
Section: utils
Priority: optional
Maintainer: Jarri Systems
Standards-Version: 4.7.0

Package: catcopy
Architecture: any
Description: Native CatCopy data exchange
CONTROL

dependencies() {
    (
        cd "$WORK/dependencies"

        dpkg-shlibdeps -O -e"$1"
    ) | sed -n 's/^shlibs:Depends=//p'
}

make_package() {
    local package="$1"
    local executable="$2"
    local description="$3"
    local stage="$WORK/$package"
    local depends

    mkdir -p \
        "$stage/DEBIAN" \
        "$stage/usr/bin" \
        "$stage/usr/share/doc/$package"

    depends="$(dependencies "$WORK/binaries/$executable")"

    test -n "$depends"

    install -m755 \
        "$WORK/binaries/$executable" \
        "$stage/usr/bin/$executable"

    install -m644 \
        "$WORK/source/LICENSE" \
        "$stage/usr/share/doc/$package/copyright"

    if test "$package" = catcopy
    then
        install -m644 \
            "$WORK/source/README.md" \
            "$stage/usr/share/doc/$package/README.md"

        install -m644 \
            "$WORK/source/LICENSE" \
            "$stage/usr/share/doc/$package/LICENSE"

        install -m644 \
            "$WORK/source/CHANGELOG.md" \
            "$stage/usr/share/doc/$package/CHANGELOG.md"

        mkdir -p "$stage/usr/share/doc/$package/docs"

        for document in "$WORK/source"/docs/*.md
        do
            install -m644 "$document" \
                "$stage/usr/share/doc/$package/docs/"
        done
    else
        printf '%s\\n' \
            "# $package" \
            "" \
            "Optional native graphical interoperability adapter." \
            "" \
            "See /usr/share/doc/catcopy/README.md" \
            "and /usr/share/doc/catcopy/docs/." \
            > "$stage/usr/share/doc/$package/README.md"
    fi

    if test "$package" = catcopy
    then
        ln -s catcopy-native "$stage/usr/bin/c"
        ln -s catcopy-native "$stage/usr/bin/catcopy"
    else
        depends="catcopy (= $VERSION), $depends"
    fi

    {
        printf 'Package: %s\n' "$package"
        printf 'Version: %s\n' "$VERSION"
        printf 'Architecture: %s\n' "$ARCH"
        printf 'Section: utils\n'
        printf 'Priority: optional\n'
        printf 'Maintainer: Jarri Systems\n'
        printf 'Depends: %s\n' "$depends"

        if test "$package" = catcopy
        then
            printf 'Suggests: openssh-client, catcopy-x11, catcopy-wayland\n'
        fi

        printf 'Description: %s\n' "$description"
        printf ' Native CatCopy 1.0 data exchange.\n'
        printf ' Graphical interoperability remains optional.\n'
    } > "$stage/DEBIAN/control"

    find "$stage" -type d \
        -exec chmod 0755 {} +

    find "$stage" \
        -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +

    local artifact="$OUT/${package}_${VERSION}_${ARCH}.deb"

    dpkg-deb \
        --root-owner-group \
        -Zxz \
        -z9 \
        --build "$stage" "$artifact"

    dpkg-deb --field "$artifact"

    sha256sum "$artifact"
}

make_package \
    catcopy \
    catcopy-native \
    "Native clipboard and data exchange engine"

make_package \
    catcopy-x11 \
    catcopy-x11 \
    "Native CatCopy X11 interoperability adapter"

make_package \
    catcopy-wayland \
    catcopy-wayland \
    "Native CatCopy Wayland interoperability adapter"

echo "===== NATIVE PACKAGE BUILD COMPLETE ====="
