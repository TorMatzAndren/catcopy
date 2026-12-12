"""Controlled Xlib source with deliberately ambiguous provenance."""

import ctypes as C
import sys

from controlled_requestor import (
    Requestor,
    Event,
    SelectionEvent,
    sync,
    flush,
)

# Reuse the established Xlib bindings without executing
# the existing incremental source's application body.
from pathlib import Path

helper = Path(__file__).with_name(
    "controlled_source.py"
)

definitions = helper.read_text().split(
    "with Requestor(sys.argv[1]) as source:",
    1,
)[0]

exec(
    compile(definitions, str(helper), "exec"),
    globals(),
)

mode = sys.argv[2]
payload = sys.argv[3].encode()

assert mode in (
    "manager",
    "fallback",
    "ordinary",
)

with Requestor(sys.argv[1]) as source:
    display = source.display

    targets = source.atom(b"TARGETS")
    atom_type = source.atom(b"ATOM")
    utf8 = source.atom(b"UTF8_STRING")

    if mode == "manager":
        manager = source.atom(b"CLIPBOARD_MANAGER")

        set_owner(
            display,
            manager,
            source.window,
            0,
        )

        sync(display, 0)

        assert get_owner(
            display,
            manager,
        ) == source.window

    set_owner(
        display,
        source.clipboard,
        source.window,
        0,
    )

    sync(display, 0)

    assert get_owner(
        display,
        source.clipboard,
    ) == source.window

    print("ready", flush=True)

    while True:
        event = source.wait(
            lambda event:
                event.type == SELECTION_REQUEST,
            timeout=30,
        )

        request = SelectionRequest.from_buffer_copy(
            event
        )

        delivered = request.property

        if request.target == targets:
            if mode == "fallback":
                delivered = 0

                print(
                    "targets refused",
                    flush=True,
                )
            else:
                values = (C.c_ulong * 2)(
                    targets,
                    utf8,
                )

                change_property(
                    display,
                    request.requestor,
                    delivered,
                    atom_type,
                    32,
                    0,
                    C.cast(
                        values,
                        C.c_void_p,
                    ),
                    len(values),
                )

        elif request.target == utf8:
            buffer = C.create_string_buffer(
                payload
            )

            change_property(
                display,
                request.requestor,
                delivered,
                utf8,
                8,
                0,
                C.cast(
                    buffer,
                    C.c_void_p,
                ),
                len(payload),
            )

            print(
                "payload delivered",
                flush=True,
            )

        else:
            delivered = 0

        response = Event()

        response.selection_event = SelectionEvent(
            SELECTION_NOTIFY,
            0,
            1,
            display,
            request.requestor,
            request.selection,
            request.target,
            delivered,
            request.time,
        )

        assert send_event(
            display,
            request.requestor,
            0,
            0,
            C.byref(response),
        )

        flush(display)
