"""Independent Xlib acceptance client.

No production dependency on libX11 is introduced.
"""

import ctypes as C
import ctypes.util
import selectors
import time

library = ctypes.util.find_library("X11")

assert library, "Independent libX11 test client unavailable"

X = C.CDLL(library)

Display = C.c_void_p
Window = C.c_ulong
Atom = C.c_ulong

PROPERTY_NOTIFY = 28
SELECTION_NOTIFY = 31

PROPERTY_NEW_VALUE = 0

PROPERTY_CHANGE_MASK = 1 << 22

CURRENT_TIME = 0
ANY_PROPERTY_TYPE = 0

SUCCESS = 0


class PropertyEvent(C.Structure):
    _fields_ = [
        ("type", C.c_int),
        ("serial", C.c_ulong),
        ("send_event", C.c_int),
        ("display", Display),
        ("window", Window),
        ("atom", Atom),
        ("time", C.c_ulong),
        ("state", C.c_int),
    ]


class SelectionEvent(C.Structure):
    _fields_ = [
        ("type", C.c_int),
        ("serial", C.c_ulong),
        ("send_event", C.c_int),
        ("display", Display),
        ("requestor", Window),
        ("selection", Atom),
        ("target", Atom),
        ("property", Atom),
        ("time", C.c_ulong),
    ]


class Event(C.Union):
    _fields_ = [
        ("type", C.c_int),
        ("property_event", PropertyEvent),
        ("selection_event", SelectionEvent),
        ("padding", C.c_long * 24),
    ]


def bind(name, result, *arguments):
    function = getattr(X, name)

    function.restype = result
    function.argtypes = arguments

    return function


open_display = bind(
    "XOpenDisplay", Display, C.c_char_p,
)

close_display = bind(
    "XCloseDisplay", C.c_int, Display,
)

root_window = bind(
    "XDefaultRootWindow", Window, Display,
)

create_window = bind(
    "XCreateSimpleWindow",
    Window,
    Display, Window,
    C.c_int, C.c_int,
    C.c_uint, C.c_uint,
    C.c_uint, C.c_ulong, C.c_ulong,
)

destroy_window = bind(
    "XDestroyWindow",
    C.c_int,
    Display, Window,
)

intern_atom = bind(
    "XInternAtom",
    Atom,
    Display, C.c_char_p, C.c_int,
)

select_input = bind(
    "XSelectInput",
    C.c_int,
    Display, Window, C.c_long,
)

convert_selection = bind(
    "XConvertSelection",
    C.c_int,
    Display, Atom, Atom, Atom,
    Window, C.c_ulong,
)

flush = bind(
    "XFlush", C.c_int, Display,
)

sync = bind(
    "XSync", C.c_int, Display, C.c_int,
)

pending = bind(
    "XPending", C.c_int, Display,
)

next_event = bind(
    "XNextEvent",
    C.c_int,
    Display, C.POINTER(Event),
)

connection_number = bind(
    "XConnectionNumber",
    C.c_int, Display,
)

delete_property = bind(
    "XDeleteProperty",
    C.c_int,
    Display, Window, Atom,
)

get_property = bind(
    "XGetWindowProperty",
    C.c_int,
    Display, Window, Atom,
    C.c_long, C.c_long, C.c_int, Atom,
    C.POINTER(Atom),
    C.POINTER(C.c_int),
    C.POINTER(C.c_ulong),
    C.POINTER(C.c_ulong),
    C.POINTER(C.c_void_p),
)

free = bind(
    "XFree", C.c_int, C.c_void_p,
)


class Requestor:
    def __init__(
        self,
        display,
        target=b"application/octet-stream",
    ):
        self.display = open_display(display.encode())

        assert self.display, "Unable to connect to isolated X11 server"

        self.window = create_window(
            self.display,
            root_window(self.display),
            0, 0,
            1, 1,
            0, 0, 0,
        )

        assert self.window

        self.clipboard = self.atom(b"CLIPBOARD")
        self.target = self.atom(target)
        self.property = self.atom(b"_CATCOPY_TEST_DATA")
        self.incr = self.atom(b"INCR")

        select_input(
            self.display,
            self.window,
            PROPERTY_CHANGE_MASK,
        )

        sync(self.display, 0)

    def atom(self, name):
        return intern_atom(
            self.display,
            name,
            0,
        )

    def wait(self, predicate, timeout=5):
        deadline = time.monotonic() + timeout

        with selectors.DefaultSelector() as selector:
            selector.register(
                connection_number(self.display),
                selectors.EVENT_READ,
            )

            while True:
                while pending(self.display):
                    event = Event()

                    next_event(
                        self.display,
                        C.byref(event),
                    )

                    if predicate(event):
                        return event

                remaining = (
                    deadline - time.monotonic()
                )

                if remaining <= 0:
                    raise TimeoutError(
                        "Expected X11 event not received"
                    )

                if not selector.select(remaining):
                    raise TimeoutError(
                        "Expected X11 event not received"
                    )

    def read_property(self):
        actual_type = Atom()
        actual_format = C.c_int()
        items = C.c_ulong()
        remaining = C.c_ulong()
        pointer = C.c_void_p()

        status = get_property(
            self.display,
            self.window,
            self.property,
            0,
            1024 * 1024,
            0,
            ANY_PROPERTY_TYPE,
            C.byref(actual_type),
            C.byref(actual_format),
            C.byref(items),
            C.byref(remaining),
            C.byref(pointer),
        )

        assert status == SUCCESS

        try:
            assert remaining.value == 0

            if actual_format.value == 32:
                values = C.cast(
                    pointer,
                    C.POINTER(C.c_ulong),
                )

                data = [
                    values[i]
                    for i in range(items.value)
                ]

            elif actual_format.value == 8:
                data = C.string_at(
                    pointer,
                    items.value,
                ) if items.value else b""

            else:
                raise AssertionError((
                    "Unexpected property format",
                    actual_format.value,
                ))

            return (
                actual_type.value,
                actual_format.value,
                data,
            )

        finally:
            if pointer:
                free(pointer)

    def begin(self):
        convert_selection(
            self.display,
            self.clipboard,
            self.target,
            self.property,
            self.window,
            CURRENT_TIME,
        )

        flush(self.display)

        event = self.wait(
            lambda event: (
                event.type == SELECTION_NOTIFY
                and event.selection_event.requestor
                == self.window
            )
        )

        assert (
            event.selection_event.property
            == self.property
        )

        kind, form, data = self.read_property()

        assert kind == self.incr
        assert form == 32
        assert len(data) == 1

        # Do not delete the announcement yet.
        # The provider must wait for our readiness.
        return data[0]

    def next_chunk(self):
        delete_property(
            self.display,
            self.window,
            self.property,
        )

        flush(self.display)

        self.wait(
            lambda event: (
                event.type == PROPERTY_NOTIFY
                and event.property_event.window
                == self.window
                and event.property_event.atom
                == self.property
                and event.property_event.state
                == PROPERTY_NEW_VALUE
            )
        )

        kind, form, data = self.read_property()

        assert kind == self.target
        assert form == 8

        return data

    def finish(self, prefix=b""):
        data = bytearray(prefix)

        while True:
            chunk = self.next_chunk()

            if not chunk:
                delete_property(
                    self.display,
                    self.window,
                    self.property,
                )

                flush(self.display)

                return bytes(data)

            data.extend(chunk)

    def close(self):
        if self.display:
            destroy_window(
                self.display,
                self.window,
            )

            sync(self.display, 0)

            close_display(self.display)

            self.display = None

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()
