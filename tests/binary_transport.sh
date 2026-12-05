#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "$0")/.." && pwd)"
C="$ROOT/bin/c"

T="$(mktemp -d)"
trap 'rm -rf -- "$T"' EXIT

mkdir -p "$T/mock"

export TMPDIR="$T"
export CAPTURE="$T/payload"
export ARGS="$T/args"
export DISPLAY=:99
export CATCOPY_PRIORITY=xclip

unset WAYLAND_DISPLAY

cat > "$T/mock/xclip" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$@" > "$ARGS"
cat > "$CAPTURE"
MOCK

cp "$T/mock/xclip" "$T/mock/wl-copy"

chmod +x "$T/mock/"*

export PATH="$T/mock:$PATH"

TEXT="$T/text.txt"
EMPTY="$T/empty.txt"
BINARY="$T/archive åäö # %.tar.gz"
OTHER="$T/other.bin"
DISGUISED="$T/archive.txt"
LATE="$T/late.txt"

printf 'Normal UTF-8: åäö\n' > "$TEXT"
: > "$EMPTY"

printf 'Fixture\n' | gzip -c > "$BINARY"
printf '\x00\xff\xfe\x01' > "$OTHER"
cp "$BINARY" "$DISGUISED"

python3 - "$LATE" <<'PY'
import sys
from pathlib import Path

Path(sys.argv[1]).write_bytes(
    b"ordinary text\n" * 100000 + b"\x00\xff"
)
PY

assert_uri() {
    grep -Fxq text/uri-list "$ARGS"

    python3 - "$CAPTURE" "$@" <<'PY'
import sys
from pathlib import Path

expected = b"".join(
    Path(p).absolute().as_uri().encode("ascii")
    + b"\r\n"
    for p in sys.argv[2:]
)

assert Path(sys.argv[1]).read_bytes() == expected
PY
}

assert_text() {
    ! grep -Fxq text/uri-list "$ARGS"
    grep -Fq 'TRANSPORT HEADER' "$CAPTURE"
}

"$C" "$TEXT"
assert_text
echo "PASS: UTF-8 text"

"$C" "$EMPTY"
assert_text
echo "PASS: Empty text"

"$C" "$BINARY"
assert_uri "$BINARY"
echo "PASS: Gzip and encoded Unicode filename"

"$C" "$BINARY" "$OTHER"
assert_uri "$BINARY" "$OTHER"
echo "PASS: Multiple binary files"

"$C" "$TEXT" "$BINARY"
assert_uri "$TEXT" "$BINARY"
echo "PASS: Mixed file selection"

"$C" "$DISGUISED"
assert_uri "$DISGUISED"
echo "PASS: Extension-independent detection"

"$C" "$LATE"
assert_uri "$LATE"
echo "PASS: Binary content beyond initial sample"

"$C" --file "$TEXT"
assert_uri "$TEXT"
echo "PASS: Explicit file transport"

"$C" --text "$TEXT"
assert_text
echo "PASS: Explicit text transport"

printf 'pipeline\n' | "$C"
printf 'pipeline\n' > "$T/expected"
cmp "$T/expected" "$CAPTURE"
echo "PASS: Existing stdin transport"

"$C" --stdout "$TEXT" > "$T/stdout"
grep -Fq 'TRANSPORT HEADER' "$T/stdout"
echo "PASS: Existing text stdout"

cp "$CAPTURE" "$T/previous"

"$C" --stdout "$BINARY" > "$T/binary-stdout"

python3 - "$T/binary-stdout" "$BINARY" <<'PYBYTES'
from pathlib import Path
import sys

actual = Path(sys.argv[1]).read_bytes()
original = Path(sys.argv[2]).read_bytes()

assert b"TRANSPORT HEADER" in actual
assert actual.endswith(original + b"\n")
PYBYTES

cmp "$T/previous" "$CAPTURE"
echo "PASS: Legacy binary stdout fidelity"

if "$C" --stdout --file "$BINARY"; then
    exit 1
fi

cmp "$T/previous" "$CAPTURE"
echo "PASS: Explicit attachment stdout rejected"

"$C" --clipboard "$BINARY"
assert_uri "$BINARY"

cp "$CAPTURE" "$T/previous"

echo "PASS: Forced clipboard attachment"

if "$C" --to nonexistent-test-host "$BINARY"; then
    exit 1
fi

cmp "$T/previous" "$CAPTURE"
echo "PASS: Remote binary transport rejected"

if "$C" "$TEXT" "$T/missing"; then
    exit 1
fi

cmp "$T/previous" "$CAPTURE"
echo "PASS: Missing file preserves destination"

CATCOPY_PRIORITY=xsel,xclip "$C" "$BINARY"
assert_uri "$BINARY"
echo "PASS: Incompatible backend skipped"

WAYLAND_DISPLAY=wayland-test \
CATCOPY_PRIORITY=wl-copy,xclip \
"$C" "$BINARY"

assert_uri "$BINARY"
grep -Fxq -- '--type' "$ARGS"
echo "PASS: Wayland MIME dispatch"

echo "===== 18 BINARY TRANSPORT CHECKS PASSED ====="
