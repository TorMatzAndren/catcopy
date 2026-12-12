"""Independent Xlib incremental clipboard source.

Deliberately pauses halfway through an announced
128 KiB representation.

Commands:
    finish -- complete the representation
    short  -- terminate below the announced lower bound
"""

import ctypes as C
import sys

from controlled_requestor import (
    bind,
    Display,
    Window,
    Atom,
    Event,
    SelectionEvent,
    Requestor,
    select_input,
    sync,
    flush,
)

SELECTION_REQUEST = 30
SELECTION_NOTIFY = 31
PROPERTY_NOTIFY = 28
PROPERTY_DELETE = 1

PROPERTY_CHANGE_MASK = 1 << 22

CHUNK = bytes(range(256)) * 256
SIZE = 2 * len(CHUNK)


class SelectionRequest(C.Structure):
    _fields_ = [
        ("type", C.c_int),
        ("serial", C.c_ulong),
        ("send_event", C.c_int),
        ("display", Display),
        ("owner", Window),
        ("requestor", Window),
        ("selection", Atom),
        ("target", Atom),
        ("property", Atom),
        ("time", C.c_ulong),
    ]


set_owner = bind(
    "XSetSelectionOwner",
    C.c_int,
    Display, Atom, Window, C.c_ulong,
)

get_owner = bind(
    "XGetSelectionOwner",
    Window,
    Display, Atom,
)

change_property = bind(
    "XChangeProperty",
    C.c_int,
    Display, Window, Atom, Atom,
    C.c_int, C.c_int,
    C.c_void_p, C.c_int,
)

send_event = bind(
    "XSendEvent",
    C.c_int,
    Display, Window, C.c_int, C.c_long,
    C.POINTER(Event),
)


with Requestor(sys.argv[1]) as source:
    display = source.display

    targets = source.atom(b"TARGETS")
    atom_type = source.atom(b"ATOM")

    def request():
        event = source.wait(
            lambda event:
                event.type == SELECTION_REQUEST,
            timeout=10,
        )

        return SelectionRequest.from_buffer_copy(
            event
        )

    def property32(
        request,
        kind,
        values,
    ):
        data = (
            C.c_ulong * len(values)
        )(*values)

        change_property(
            display,
            request.requestor,
            request.property,
            kind,
            32,
            0,
            C.cast(data, C.c_void_p),
            len(values),
        )

    def property8(request, data):
        buffer = C.create_string_buffer(data)

        change_property(
            display,
            request.requestor,
            request.property,
            source.target,
            8,
            0,
            C.cast(buffer, C.c_void_p),
            len(data),
        )

        flush(display)

    def notify(request):
        event = Event()

        event.selection_event = SelectionEvent(
            SELECTION_NOTIFY,
            0,
            1,
            display,
            request.requestor,
            request.selection,
            request.target,
            request.property,
            request.time,
        )

        assert send_event(
            display,
            request.requestor,
            0,
            0,
            C.byref(event),
        )

        flush(display)

    def wait_deleted(request):
        source.wait(
            lambda event: (
                event.type == PROPERTY_NOTIFY
                and event.property_event.window
                    == request.requestor
                and event.property_event.atom
                    == request.property
                and event.property_event.state
                    == PROPERTY_DELETE
            ),
            timeout=10,
        )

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

    discovery = request()

    assert discovery.target == targets

    property32(
        discovery,
        atom_type,
        [targets, source.target],
    )

    notify(discovery)

    transfer = request()

    assert transfer.target == source.target

    select_input(
        display,
        transfer.requestor,
        PROPERTY_CHANGE_MASK,
    )

    sync(display, 0)

    property32(
        transfer,
        source.incr,
        [SIZE],
    )

    notify(transfer)

    wait_deleted(transfer)

    property8(transfer, CHUNK)

    wait_deleted(transfer)

    # The receiver has accepted and acknowledged
    # the first chunk, but cannot yet publish.
    print("paused", flush=True)

    action = sys.stdin.readline().strip()

    if action == "finish":
        property8(transfer, CHUNK)

        wait_deleted(transfer)

        property8(transfer, b"")

    elif action == "short":
        property8(transfer, b"")

    else:
        sys.exit(0)

    print("terminated", flush=True)

    # Retain graphical ownership until the parent
    # explicitly terminates this source.
    sys.stdin.readline()
