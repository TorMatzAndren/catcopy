"""Independent Qt multi-representation clipboard source."""

import sys

from PyQt6.QtCore import QMimeData, QByteArray
from PyQt6.QtWidgets import QApplication

app = QApplication([])

mime = QMimeData()

for specification in sys.argv[1:]:
    media, path = specification.split("=", 1)

    with open(path, "rb") as stream:
        mime.setData(
            media,
            QByteArray(stream.read()),
        )

app.clipboard().setMimeData(mime)

print("ready", flush=True)

sys.exit(app.exec())
