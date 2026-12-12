#![forbid(unsafe_code)]

//! Optional native Wayland interoperability.
//!
//! This initial component establishes connection
//! and protocol capability negotiation only.

mod acquisition;
mod capabilities;
mod observe;
mod ownership;
mod privacy;
mod publication;
mod scheduler;
mod transport;

use capabilities::{Capabilities, EXT, Global, SEAT, WLR};

use std::error::Error;
use std::io;
use std::process::ExitCode;

use wayland_client::{Connection, Proxy, globals::registry_queue_init};

use wayland_protocols::ext::data_control::v1::client::ext_data_control_manager_v1::ExtDataControlManagerV1;

use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1;

fn connect(observe: bool, provide: bool, acquire: bool) -> Result<(), Box<dyn Error>> {
    let connection = Connection::connect_to_env()?;

    let (globals, queue) = registry_queue_init::<observe::State>(&connection)?;

    assert_eq!(EXT, ExtDataControlManagerV1::interface().name,);

    assert_eq!(WLR, ZwlrDataControlManagerV1::interface().name,);

    let mut capabilities = Capabilities::default();

    for global in globals.contents().clone_list() {
        let entry = Global {
            name: global.name,
            version: global.version,
        };

        match global.interface.as_str() {
            EXT => {
                if capabilities.ext.replace(entry).is_some() {
                    return Err("Multiple EXT managers advertised".into());
                }
            }

            WLR => {
                if capabilities.wlr.replace(entry).is_some() {
                    return Err("Multiple WLR managers advertised".into());
                }
            }

            SEAT => capabilities.seats.push(entry),

            _ => {}
        }
    }

    println!("seats={}", capabilities.seats.len());

    println!(
        "ext_version={}",
        capabilities.ext.map_or(0, |global| global.version),
    );

    println!(
        "wlr_version={}",
        capabilities.wlr.map_or(0, |global| global.version),
    );

    let negotiated = capabilities.negotiate()?;

    if observe || provide || acquire {
        return observe::run(connection, globals, queue, negotiated, provide, acquire);
    }

    println!("protocol={}", negotiated.protocol.as_str());
    println!("manager_global={}", negotiated.manager.name);
    println!("manager_version={}", negotiated.manager.version);
    println!("seat_global={}", negotiated.seat.name);
    println!("seat_version={}", negotiated.seat.version);

    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();

    match arguments.as_slice() {
        [argument] if argument == "--version" => {
            println!("catcopy-wayland {}", env!("CARGO_PKG_VERSION"),);

            Ok(())
        }

        [argument] if argument == "--probe" => connect(false, false, false),

        [argument] if argument == "--observe" => connect(true, false, false),

        [argument] if argument == "--provide" => connect(false, true, false),

        [argument] if argument == "--acquire" => connect(false, false, true),

        [argument] if argument == "--sync" => connect(false, true, true),

        [argument] if argument == "--help" || argument == "-h" => {
            println!(
                "Usage: catcopy-wayland \
                 --probe | --observe | --provide | --acquire | --sync | --version | --help"
            );

            Ok(())
        }

        _ => {
            Err(io::Error::new(io::ErrorKind::InvalidInput, "Invalid operation; see --help").into())
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,

        Err(error) => {
            eprintln!("catcopy-wayland: {error}");

            ExitCode::FAILURE
        }
    }
}
