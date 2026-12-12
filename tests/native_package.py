#!/usr/bin/env python3
"""Verify the native Debian package payload and ownership."""

import io
import stat
import subprocess
import sys
import tarfile
from pathlib import Path

package = Path(sys.argv[1])

name = subprocess.check_output(
    ["dpkg-deb", "-f", str(package), "Package"],
    text=True,
).strip()

executables = {
    "catcopy": "catcopy-native",
    "catcopy-x11": "catcopy-x11",
    "catcopy-wayland": "catcopy-wayland",
}

executable = executables[name]

expected = {
    f"usr/bin/{executable}": 0o755,
    f"usr/share/doc/{name}/copyright": 0o644,
    f"usr/share/doc/{name}/README.md": 0o644,
}

if name == "catcopy":
    root = Path(__file__).resolve().parents[1]

    expected.update({
        "usr/share/doc/catcopy/LICENSE": 0o644,
        "usr/share/doc/catcopy/CHANGELOG.md": 0o644,
    })

    for document in sorted(
        (root / "docs").glob("*.md")
    ):
        expected[
            f"usr/share/doc/catcopy/docs/{document.name}"
        ] = 0o644

links = (
    {
        "usr/bin/c": "catcopy-native",
        "usr/bin/catcopy": "catcopy-native",
    }
    if name == "catcopy"
    else {}
)

payload = subprocess.check_output(
    ["dpkg-deb", "--fsys-tarfile", str(package)]
)

seen = set()
seen_links = set()

with tarfile.open(
    fileobj=io.BytesIO(payload),
    mode="r:",
) as archive:

    for member in archive:
        path = member.name.removeprefix("./")
        mode = stat.S_IMODE(member.mode)

        assert member.uid == 0, path
        assert member.gid == 0, path

        if member.isdir():
            assert mode == 0o755, path

        elif member.isfile():
            assert path in expected, path
            assert mode == expected[path], path

            seen.add(path)

        elif member.issym():
            assert path in links, path
            assert member.linkname == links[path], path

            seen_links.add(path)

        else:
            raise AssertionError(
                ("Unexpected package member", path)
            )

assert seen == set(expected)
assert seen_links == set(links)

control = subprocess.check_output(
    ["dpkg-deb", "--ctrl-tarfile", str(package)]
)

with tarfile.open(
    fileobj=io.BytesIO(control),
    mode="r:",
) as archive:
    for member in archive:
        path = member.name.removeprefix("./")

        assert path in (
            "",
            ".",
            "control",
        ), path

print("PASS: Exact package payload:", name)
print("PASS: Root ownership and installation permissions")
print("PASS: No maintainer-script side effects")
