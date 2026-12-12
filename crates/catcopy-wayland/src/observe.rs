//! Read-only Wayland data-control observation.
//!
//! Both protocol implementations feed the same
//! selection lifecycle. No payloads are requested
//! and no clipboard ownership is modified.

use crate::acquisition::{self, Capture, Status};
use crate::capabilities::{Negotiated, Protocol};
use crate::ownership::Ownership;
use crate::publication::Publication;

use crate::scheduler::Scheduler;
use catcopy_wayland::outgoing::SCRATCH_SIZE;
use rustix::event::Timespec;
use std::os::fd::AsFd;
use std::time::Instant;

use catcopy_store::{SelectionEvent, StoreDirectory};
use catcopy_wayland::outgoing::Transfer;
use rustix::event::{PollFd, PollFlags, poll};
use std::os::fd::OwnedFd;
use std::path::PathBuf;
use wayland_protocols::ext::data_control::v1::client::ext_data_control_source_v1 as ext_source;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_source_v1 as wlr_source;

use std::collections::HashMap;
use std::error::Error;
use std::io::{self, Write};

use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle,
    backend::ObjectId,
    globals::{GlobalList, GlobalListContents},
    protocol::{wl_registry, wl_seat},
};

use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1 as ext_device, ext_data_control_manager_v1 as ext_manager,
    ext_data_control_offer_v1 as ext_offer,
};

use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1 as wlr_device, zwlr_data_control_manager_v1 as wlr_manager,
    zwlr_data_control_offer_v1 as wlr_offer,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone)]
enum Offer {
    Ext(ext_offer::ExtDataControlOfferV1),
    Wlr(wlr_offer::ZwlrDataControlOfferV1),
}

impl Offer {
    fn id(&self) -> ObjectId {
        match self {
            Self::Ext(offer) => offer.id(),
            Self::Wlr(offer) => offer.id(),
        }
    }

    fn destroy(self) {
        match self {
            Self::Ext(offer) => offer.destroy(),
            Self::Wlr(offer) => offer.destroy(),
        }
    }
}

enum Device {
    Ext(ext_device::ExtDataControlDeviceV1),
    Wlr(wlr_device::ZwlrDataControlDeviceV1),
}

enum Manager {
    Ext(ext_manager::ExtDataControlManagerV1),
    Wlr(wlr_manager::ZwlrDataControlManagerV1),
}

pub struct State {
    offers: HashMap<ObjectId, Vec<String>>,
    clipboard: Option<Offer>,
    primary: Option<Offer>,
    initial_selection: bool,
    generation: u64,
    selected_seat: Option<u32>,
    selected_manager: Option<u32>,
    finished: bool,
    failure: Option<String>,
    scheduler: Scheduler,
    ownership: Ownership<ObjectId>,
}

impl State {
    pub fn new() -> Self {
        Self {
            offers: HashMap::new(),
            clipboard: None,
            primary: None,
            initial_selection: false,
            generation: 0,
            selected_seat: None,
            selected_manager: None,
            finished: false,
            failure: None,
            scheduler: Scheduler::default(),
            ownership: Ownership::default(),
        }
    }

    fn emit(&mut self, message: impl std::fmt::Display) {
        if self.failure.is_some() {
            return;
        }

        let mut output = io::stdout().lock();

        if let Err(error) = writeln!(output, "{message}",).and_then(|_| output.flush()) {
            self.failure = Some(error.to_string());
        }
    }

    fn introduce(&mut self, offer: Offer) {
        if self.offers.insert(offer.id(), Vec::new()).is_some() {
            self.failure = Some("Duplicate data offer".into());
        }
    }

    fn mime(&mut self, identity: ObjectId, media: String) {
        match self.offers.get_mut(&identity) {
            Some(types) => {
                if !types.contains(&media) {
                    types.push(media);
                }
            }

            None => {
                self.failure = Some("MIME declaration for unknown offer".into());
            }
        }
    }

    fn release(&mut self, offer: Offer) {
        self.offers.remove(&offer.id());
        offer.destroy();
    }

    fn selection(&mut self, next: Option<Offer>, primary: bool) {
        let previous = if primary {
            self.primary.take()
        } else {
            self.clipboard.take()
        };

        if let Some(previous) = previous {
            self.release(previous);
        }

        let types = match next.as_ref() {
            Some(offer) => match self.offers.get(&offer.id()) {
                Some(types) => types.clone(),

                None => {
                    self.failure = Some("Selection references unknown offer".into());

                    return;
                }
            },

            None => Vec::new(),
        };

        if primary {
            self.primary = next;

            // PRIMARY is deliberately not exposed
            // as an ordinary clipboard event.
            return;
        }

        let initial = !self.initial_selection;

        self.initial_selection = true;
        self.generation += 1;

        let present = next.is_some();

        self.clipboard = next;

        let generation = self.generation;

        self.emit(format_args!(
            "selection generation={generation} initial={initial} present={present} types={}",
            types.len(),
        ));

        for media in types {
            // Escaped diagnostic only. External
            // MIME strings are not trusted log syntax.
            self.emit(format_args!("mime {media:?}"));
        }
    }

    fn check(&self) -> Result<()> {
        if let Some(error) = &self.failure {
            return Err(error.clone().into());
        }

        if self.finished {
            return Err("Wayland data-control device invalidated".into());
        }

        Ok(())
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::GlobalRemove { name } = event
            && (state.selected_seat == Some(name) || state.selected_manager == Some(name))
        {
            state.finished = true;
        }
    }
}

wayland_client::delegate_noop!(
    State: ignore wl_seat::WlSeat
);

wayland_client::delegate_noop!(
    State: ext_manager::ExtDataControlManagerV1
);

wayland_client::delegate_noop!(
    State: wlr_manager::ZwlrDataControlManagerV1
);

macro_rules! device_dispatch {
    (
        $module:ident,
        $device:ident,
        $offer_module:ident,
        $offer:ident,
        $variant:ident
    ) => {
        impl Dispatch<$module::$device, ()> for State {
            fn event(
                state: &mut Self,
                _: &$module::$device,
                event: $module::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $module::Event::DataOffer { id } => {
                        state.introduce(
                            Offer::$variant(id),
                        );
                    }

                    $module::Event::Selection { id } => {
                        state.selection(
                            id.map(Offer::$variant),
                            false,
                        );
                    }

                    $module::Event::PrimarySelection { id } => {
                        state.selection(
                            id.map(Offer::$variant),
                            true,
                        );
                    }

                    $module::Event::Finished => {
                        state.finished = true;
                    }

                    _ => {}
                }
            }

            wayland_client::event_created_child!(
                State,
                $module::$device,
                [
                    $module::EVT_DATA_OFFER_OPCODE =>
                        ($offer_module::$offer, ())
                ]
            );
        }

        impl Dispatch<$offer_module::$offer, ()> for State {
            fn event(
                state: &mut Self,
                offer: &$offer_module::$offer,
                event: $offer_module::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let $offer_module::Event::Offer {
                    mime_type,
                } = event {
                    state.mime(
                        offer.id(),
                        mime_type,
                    );
                }
            }
        }
    };
}

device_dispatch!(
    ext_device,
    ExtDataControlDeviceV1,
    ext_offer,
    ExtDataControlOfferV1,
    Ext
);

device_dispatch!(
    wlr_device,
    ZwlrDataControlDeviceV1,
    wlr_offer,
    ZwlrDataControlOfferV1,
    Wlr
);

pub fn run(
    connection: Connection,
    globals: GlobalList,
    mut queue: EventQueue<State>,
    negotiated: Negotiated,
    provide: bool,
    acquire: bool,
) -> Result<()> {
    let mut state = State::new();

    state.selected_seat = Some(negotiated.seat.name);

    state.selected_manager = Some(negotiated.manager.name);

    let handle = queue.handle();

    // Bind the exact negotiated seat. Do not
    // silently choose another multi-instance global.
    let seat: wl_seat::WlSeat = globals.registry().bind(
        negotiated.seat.name,
        negotiated.seat.version.min(2),
        &handle,
        (),
    );

    let (manager, device) = match negotiated.protocol {
        Protocol::Ext => {
            let manager: ext_manager::ExtDataControlManagerV1 = globals.registry().bind(
                negotiated.manager.name,
                negotiated.manager.version,
                &handle,
                (),
            );

            let device = manager.get_data_device(&seat, &handle, ());

            (Manager::Ext(manager), Device::Ext(device))
        }

        Protocol::Wlr => {
            let manager: wlr_manager::ZwlrDataControlManagerV1 = globals.registry().bind(
                negotiated.manager.name,
                negotiated.manager.version,
                &handle,
                (),
            );

            let device = manager.get_data_device(&seat, &handle, ());

            (Manager::Wlr(manager), Device::Wlr(device))
        }
    };

    let result = (|| -> Result<()> {
        queue.roundtrip(&mut state)?;

        state.check()?;

        if !state.initial_selection {
            return Err("Initial clipboard selection missing".into());
        }

        if acquire {
            return acquire_loop(&connection, &mut queue, &mut state);
        }

        if provide {
            return provide_loop(&connection, &manager, &device, &mut queue, &mut state);
        }

        state.emit("ready");

        state.check()?;

        loop {
            queue.blocking_dispatch(&mut state)?;

            state.check()?;
        }
    })();

    if let Some(offer) = state.clipboard.take() {
        state.release(offer);
    }

    if let Some(offer) = state.primary.take() {
        state.release(offer);
    }

    match device {
        Device::Ext(device) => device.destroy(),
        Device::Wlr(device) => device.destroy(),
    }

    match manager {
        Manager::Ext(manager) => manager.destroy(),
        Manager::Wlr(manager) => manager.destroy(),
    }

    let _ = connection.flush();

    result
}

fn open_store() -> io::Result<StoreDirectory> {
    match std::env::var_os("CATCOPY_STORE") {
        Some(path) => StoreDirectory::open(PathBuf::from(path)),

        None => StoreDirectory::open_default(),
    }
}

fn send_representation(state: &mut State, publication: &Publication, media: &str, fd: OwnedFd) {
    match publication.reader(media) {
        Ok(Some(reader)) => match Transfer::new(reader, fd) {
            Ok(transfer) => {
                state.scheduler.admit(transfer);
            }

            Err(error) => {
                eprintln!("catcopy-wayland: transfer setup: {error}",);
            }
        },

        Ok(None) => {}

        Err(error) => {
            eprintln!("catcopy-wayland: retained reader: {error}",);
        }
    }
}

macro_rules! source_dispatch {
    ($module:ident, $source:ident) => {
        impl Dispatch<$module::$source, Publication> for State {
            fn event(
                state: &mut Self,
                source: &$module::$source,
                event: $module::Event,
                publication: &Publication,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                match event {
                    $module::Event::Send { mime_type, fd } => {
                        send_representation(state, publication, &mime_type, fd);
                    }

                    $module::Event::Cancelled => {
                        let current = state.ownership.cancel(&source.id());

                        source.destroy();

                        state.emit(format_args!("source cancelled current={current}",));
                    }

                    _ => {}
                }
            }
        }
    };
}

source_dispatch!(ext_source, ExtDataControlSourceV1);

source_dispatch!(wlr_source, ZwlrDataControlSourceV1);

fn publish(
    manager: &Manager,
    device: &Device,
    handle: &QueueHandle<State>,
    store: &StoreDirectory,
    clear: bool,
    state: &mut State,
) -> Result<()> {
    let Some(publication) = Publication::prepare(store)? else {
        if clear {
            state.ownership.clear();

            match device {
                Device::Ext(device) => {
                    device.set_selection(None);
                }

                Device::Wlr(device) => {
                    device.set_selection(None);
                }
            }
        }

        return Ok(());
    };

    let id = publication.id;

    let types: Vec<String> = publication.types().map(str::to_owned).collect();

    match (manager, device) {
        (Manager::Ext(manager), Device::Ext(device)) => {
            let source = manager.create_data_source(handle, publication);

            for media in types {
                source.offer(media);
            }

            state.ownership.submit(source.id());

            device.set_selection(Some(&source));
        }

        (Manager::Wlr(manager), Device::Wlr(device)) => {
            let source = manager.create_data_source(handle, publication);

            for media in types {
                source.offer(media);
            }

            state.ownership.submit(source.id());

            device.set_selection(Some(&source));
        }

        _ => {
            return Err("Mismatched Wayland protocol objects".into());
        }
    }

    debug_assert!(state.ownership.has_submitted());

    state.emit(format_args!("published {id}"));

    state.check()?;

    Ok(())
}

fn provide_loop(
    connection: &Connection,
    manager: &Manager,
    device: &Device,
    queue: &mut EventQueue<State>,
    state: &mut State,
) -> Result<()> {
    let store = open_store()?;

    // Subscribe before reading the initial publication.
    let mut subscription = store.subscribe_selection("clipboard")?;

    let handle = queue.handle();

    publish(manager, device, &handle, &store, false, state)?;

    connection.flush()?;

    state.emit("ready");
    state.check()?;

    loop {
        queue.dispatch_pending(state)?;

        state.check()?;

        let events = subscription.drain()?;

        if events.contains(&SelectionEvent::Invalidated) {
            return Err("Native selection subscription invalidated".into());
        }

        if !events.is_empty() {
            publish(manager, device, &handle, &store, true, state)?;
        }

        state.scheduler.expire();

        connection.flush()?;

        // Synchronize the socket-read boundary before
        // entering the multi-descriptor kernel wait.
        let Some(guard) = connection.prepare_read() else {
            continue;
        };

        let (wayland_ready, transfer_ready) = {
            let mut descriptors = vec![
                PollFd::new(connection, PollFlags::IN),
                PollFd::new(&subscription, PollFlags::IN),
            ];

            descriptors.extend(state.scheduler.descriptors());

            let timeout = state.scheduler.timeout();

            match poll(&mut descriptors, timeout.as_ref()) {
                Ok(_) => {}

                Err(rustix::io::Errno::INTR) => {
                    continue;
                }

                Err(error) => {
                    return Err(error.into());
                }
            }

            for descriptor in &descriptors[..2] {
                if descriptor
                    .revents()
                    .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)
                {
                    return Err("Wayland provider event source disconnected".into());
                }
            }

            (
                descriptors[0].revents().contains(PollFlags::IN),
                descriptors[2..]
                    .iter()
                    .map(PollFd::revents)
                    .collect::<Vec<_>>(),
            )
        };

        if wayland_ready {
            guard.read()?;
        } else {
            drop(guard);
        }

        state.scheduler.advance(&transfer_ready);
    }
}

fn request_representation(offer: &Offer, media: String, writer: OwnedFd) {
    match offer {
        Offer::Ext(offer) => {
            offer.receive(media, writer.as_fd());
        }

        Offer::Wlr(offer) => {
            offer.receive(media, writer.as_fd());
        }
    }

    // Only the compositor/source retains the
    // sending end after this function returns.
}

fn request_next(store: &StoreDirectory, state: &State, capture: &mut Capture) -> Result<bool> {
    let Some(offer) = state.clipboard.as_ref() else {
        return Ok(false);
    };

    let Some((media, writer)) = capture.start_next(store)? else {
        return Ok(false);
    };

    request_representation(offer, media, writer);

    Ok(true)
}

fn acquire_loop(
    connection: &Connection,
    queue: &mut EventQueue<State>,
    state: &mut State,
) -> Result<()> {
    let store = open_store()?;

    let mut subscription = store.subscribe_selection("clipboard")?;

    let mut observed_generation = None;
    let mut capture: Option<Capture> = None;
    let mut scratch = [0_u8; SCRATCH_SIZE];

    // A completed transfer is committed only after
    // already queued protocol events are dispatched.
    let mut completed = false;

    state.emit("ready");
    state.check()?;

    loop {
        queue.dispatch_pending(state)?;

        state.check()?;

        let events = subscription.drain()?;

        if events.contains(&SelectionEvent::Invalidated) {
            return Err("Native selection subscription invalidated".into());
        }

        // A graphical generation replacement
        // invalidates all earlier staged representations.
        if observed_generation != Some(state.generation) {
            capture = None;
            completed = false;

            observed_generation = Some(state.generation);

            if let Some(offer) = state.clipboard.as_ref() {
                let offered = state
                    .offers
                    .get(&offer.id())
                    .ok_or("Missing graphical offer declarations")?;

                let mut next = Capture::new(&store, state.generation, offered)?;

                if request_next(&store, state, &mut next)? {
                    capture = Some(next);
                }
            }
        }

        // Native publication replacement invalidates
        // the acquisition's original expectation.
        if let Some(active) = capture.as_ref()
            && acquisition::current_id(&store)? != active.expected
        {
            capture = None;
            completed = false;

            state.emit("acquisition cancelled: native selection changed");
        }

        if completed {
            completed = false;

            if let Some(active) = capture.take()
                && active.generation == state.generation
            {
                match active.commit(&store) {
                    Ok(Some(id)) => {
                        state.emit(format_args!("imported {id}"));
                    }

                    Ok(None) => {
                        state.emit("acquisition declined");
                    }

                    Err(error) => {
                        eprintln!("catcopy-wayland: acquisition commit: {error}",);
                    }
                }
            }
        }

        if let Some(active) = capture.as_ref()
            && active.deadline() <= Instant::now()
        {
            capture = None;

            state.emit("acquisition expired");
        }

        connection.flush()?;

        let Some(guard) = connection.prepare_read() else {
            continue;
        };

        let (wayland_ready, native_ready, incoming_ready) = {
            let mut descriptors = vec![
                PollFd::new(connection, PollFlags::IN),
                PollFd::new(&subscription, PollFlags::IN),
            ];

            if let Some(active) = capture.as_ref()
                && let Some(incoming) = active.incoming()
            {
                descriptors.push(PollFd::new(incoming, PollFlags::IN));
            }

            let timeout = capture.as_ref().map(|active| {
                let duration = active.deadline().saturating_duration_since(Instant::now());

                Timespec {
                    tv_sec: duration.as_secs() as i64,
                    tv_nsec: duration.subsec_nanos() as _,
                }
            });

            match poll(&mut descriptors, timeout.as_ref()) {
                Ok(_) => {}

                Err(rustix::io::Errno::INTR) => {
                    continue;
                }

                Err(error) => {
                    return Err(error.into());
                }
            }

            for descriptor in &descriptors[..2] {
                if descriptor
                    .revents()
                    .intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL)
                {
                    return Err("Wayland acquisition event source disconnected".into());
                }
            }

            (
                descriptors[0].revents().contains(PollFlags::IN),
                descriptors[1].revents().contains(PollFlags::IN),
                descriptors
                    .get(2)
                    .map(PollFd::revents)
                    .unwrap_or(PollFlags::empty()),
            )
        };

        // Reconcile protocol/native notifications
        // before consuming more of an incoming offer.
        if wayland_ready {
            guard.read()?;

            continue;
        }

        drop(guard);

        if native_ready {
            continue;
        }

        if incoming_ready.intersects(PollFlags::ERR | PollFlags::NVAL) {
            capture = None;

            state.emit("acquisition descriptor failed");

            continue;
        }

        // HUP may coexist with readable payload
        // bytes. Drain to EOF rather than discarding.
        if incoming_ready.intersects(PollFlags::IN | PollFlags::HUP)
            && let Some(active) = capture.as_mut()
        {
            match active.advance(&mut scratch) {
                Ok(Status::Pending) => {}

                Ok(Status::Next) => {
                    if !request_next(&store, state, active)? {
                        capture = None;
                    }
                }

                Ok(Status::Complete) => {
                    completed = true;
                }

                Err(error) => {
                    eprintln!("catcopy-wayland: acquisition transfer: {error}",);

                    capture = None;
                }
            }
        }
    }
}
