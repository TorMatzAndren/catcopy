#!/usr/bin/env bash
set -euo pipefail
umask 077

ROOT="$(cd -- "$(dirname -- "$0")/.." && pwd)"
C="$ROOT/bin/c"

T="$(mktemp -d)"
trap 'rm -rf -- "$T"' EXIT

mkdir -p "$T/mock"

export TMPDIR="$T"
export CAPTURE="$T/payload"
export DISPLAY=:99
export CATCOPY_PRIORITY=xclip

unset WAYLAND_DISPLAY

cat > "$T/mock/xclip" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
cat > "$CAPTURE"
MOCK

chmod +x "$T/mock/xclip"

export PATH="$T/mock:$PATH"

printf 'text fixture\n' > "$T/source.txt"
printf 'binary fixture\n' | gzip -c > "$T/archive.tar.gz"

check_silent() {
    test ! -s "$T/stderr"
}

echo "--- DEFAULT STDIN ---"

printf 'pipeline\n' |
    "$C" > "$T/stdout" 2> "$T/stderr"

check_silent
test ! -s "$T/stdout"

printf 'pipeline\n' > "$T/expected"
cmp "$T/expected" "$CAPTURE"

echo "PASS: Default stdin silent and byte-correct"

echo "--- EXPLICIT CLIPBOARD STDIN ---"

printf 'clipboard\n' |
    "$C" --clipboard > "$T/stdout" 2> "$T/stderr"

check_silent

printf 'clipboard\n' > "$T/expected"
cmp "$T/expected" "$CAPTURE"

echo "PASS: Explicit clipboard stdin silent"

echo "--- STDOUT STDIN ---"

printf 'stdout\n' |
    "$C" --stdout > "$T/stdout" 2> "$T/stderr"

check_silent

printf 'stdout\n' > "$T/expected"
cmp "$T/expected" "$T/stdout"

echo "PASS: Explicit stdout stdin silent"

echo "--- VERBOSE STDIN ---"

printf 'verbose\n' |
    "$C" --verbose > "$T/stdout" 2> "$T/stderr"

grep -Fq 'Copied to clipboard' "$T/stderr"
grep -Fq 'Captured stdin' "$T/stderr"

echo "PASS: Explicit verbose stdin"

echo "--- ORDINARY TEXT FILE ---"

"$C" "$T/source.txt" > "$T/stdout" 2> "$T/stderr"

grep -Fq 'Captured file(s)' "$T/stderr"
grep -Fq 'text fixture' "$CAPTURE"

echo "PASS: Text file confirmation preserved"

echo "--- ORDINARY BINARY FILE ---"

"$C" "$T/archive.tar.gz" > "$T/stdout" 2> "$T/stderr"

grep -Fq 'Copied file reference(s)' "$T/stderr"
grep -Fq 'file://' "$CAPTURE"

echo "PASS: Binary file confirmation preserved"

echo "--- QUIET TEXT FILE ---"

"$C" --quiet "$T/source.txt" \
    > "$T/stdout" 2> "$T/stderr"

check_silent
grep -Fq 'text fixture' "$CAPTURE"

echo "PASS: Explicit quiet text file"

echo "--- QUIET BINARY FILE ---"

"$C" --quiet "$T/archive.tar.gz" \
    > "$T/stdout" 2> "$T/stderr"

check_silent
grep -Fq 'file://' "$CAPTURE"

echo "PASS: Explicit quiet binary file"

echo "--- COMMAND STATUS ---"

"$C" --stdout -- printf 'command\n' \
    > "$T/stdout" 2> "$T/stderr"

grep -Fq 'Captured command output' "$T/stderr"

echo "PASS: Ordinary command confirmation preserved"

echo "--- QUIET COMMAND STATUS ---"

"$C" --quiet --stdout -- printf 'quiet command\n' \
    > "$T/stdout" 2> "$T/stderr"

check_silent

printf 'quiet command\n' > "$T/expected"
cmp "$T/expected" "$T/stdout"

echo "PASS: Explicit quiet command"

echo "--- QUIET MISSING FILE ---"

if "$C" --quiet "$T/missing" \
    > "$T/stdout" 2> "$T/stderr"
then
    exit 1
fi

grep -Fq 'ERROR:' "$T/stderr"

echo "PASS: Quiet mode preserves missing file errors"

echo "--- QUIET FAILED COMMAND ---"

if "$C" --quiet --stdout -- bash -c 'exit 7' \
    > "$T/stdout" 2> "$T/stderr"
then
    exit 1
else
    test "$?" -eq 7
fi

grep -Fq 'Command failed without output' "$T/stderr"

echo "PASS: Quiet mode preserves command failure diagnostics"

echo "--- BACKEND FAILURE ---"

cat > "$T/mock/xclip" <<'MOCK'
#!/usr/bin/env bash
cat >/dev/null
echo "controlled backend error" >&2
exit 9
MOCK

if printf 'failure\n' |
    "$C" > "$T/stdout" 2> "$T/stderr"
then
    exit 1
else
    test "$?" -eq 9
fi

grep -Fq 'controlled backend error' "$T/stderr"

echo "PASS: Automatic quiet mode preserves backend errors"

echo "--- ASYNCHRONOUS PROCESS SUBSTITUTION ---"

cat > "$T/mock/xclip" <<'MOCK'
#!/usr/bin/env bash
sleep 0.3
cat > "$CAPTURE"
MOCK

python3 - "$C" <<'PYASYNC'
import subprocess
import sys

c = sys.argv[1]

result = subprocess.run(
    [
        "bash", "-c",
        'printf "payload\\n" | tee >("$1"); '
        'printf "NEXT PROMPT\\n"',
        "test", c,
    ],
    capture_output=True,
    timeout=10,
)

assert result.returncode == 0
assert result.stdout == b"payload\nNEXT PROMPT\n"
assert result.stderr == b"", result.stderr

print("PASS: No late status messages after next prompt")
PYASYNC

echo "===== 14 STATUS OUTPUT CHECKS PASSED ====="
