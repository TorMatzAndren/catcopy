"""Independent Qt application with graceful shutdown."""

import sys

from pathlib import Path

from PyQt6.QtCore import (
    QByteArray,
    QMimeData,
    QSocketNotifier,
    QTimer,
)

from PyQt6.QtWidgets import QApplication

app = QApplication([])

mime = QMimeData()

mime.setData(
    "text/plain",
    QByteArray(
        Path(sys.argv[1]).read_bytes()
    ),
)

if "--private" in sys.argv:
    mime.setData(
        "_JARRI_CATCOPY_PRIVATE",
        QByteArray(b"exclude"),
    )

app.clipboard().setMimeData(mime)


def shutdown(*_):
    notifier.setEnabled(False)

    command = sys.stdin.readline().strip()

    if command != "quit":
        raise RuntimeError(
            "Unexpected shutdown command"
        )

    app.quit()


notifier = QSocketNotifier(
    sys.stdin.fileno(),
    QSocketNotifier.Type.Read,
)

notifier.activated.connect(shutdown)

QTimer.singleShot(
    0,
    lambda: print("ready", flush=True),
)

sys.exit(app.exec())
