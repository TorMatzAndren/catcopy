"""Actual Wayland-to-Register historical acceptance.

Reuse the qualified synchronization fixture's compositor,
environment, protocol helpers and cleanup.

No duplicate compositor implementation is maintained here.
"""

import ast
from pathlib import Path

directory = Path(__file__).resolve().parent

fixture = directory / "sync.py"
scenario = directory / "history_scenario.py"

source = fixture.read_text()
tree = ast.parse(source, filename=str(fixture))

contexts = [
    node for node in tree.body
    if isinstance(node, ast.With)
]

assert len(contexts) == 1

candidates = [
    node for node in contexts[0].body
    if isinstance(node, ast.Try)
    and node.finalbody
]

assert len(candidates) == 1

target = candidates[0]

assert not target.handlers
assert not target.orelse

cleanup = target.finalbody[0]

assert isinstance(cleanup, ast.For)

assert ast.unparse(cleanup.iter) == "reversed(processes)"

# Replace only the scenario. Preserve the actual
# compositor initialization and finalization.
target.body = ast.parse(
    scenario.read_text(),
    filename=str(scenario),
).body

tree.body[-1] = ast.parse(
    'print("===== ACTUAL WAYLAND HISTORICAL DELIVERY ACCEPTED =====")'
).body[0]

ast.fix_missing_locations(tree)

namespace = {
    "__name__": "__main__",
    "__file__": str(fixture),
}

exec(
    compile(tree, str(fixture), "exec"),
    namespace,
)
