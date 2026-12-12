//! Read-only Wayland data-control observation.
//!
//! Both protocol implementations feed the same
//! selection lifecycle. No payloads are requested
//! and no clipboard ownership is modified.

use crate::capabilities::{Negotiated, Protocol};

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
