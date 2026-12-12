//! Runtime compositor capability selection.
//!
//! Prefer upstream EXT data-control. Retain WLR
//! compatibility without binding both protocols.

use std::io;

pub const EXT: &str = "ext_data_control_manager_v1";
pub const WLR: &str = "zwlr_data_control_manager_v1";
pub const SEAT: &str = "wl_seat";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Ext,
    Wlr,
}

impl Protocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ext => "ext",
            Self::Wlr => "wlr",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Global {
    pub name: u32,
    pub version: u32,
}

#[derive(Debug, Default)]
pub struct Capabilities {
    pub ext: Option<Global>,
    pub wlr: Option<Global>,
    pub seats: Vec<Global>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Negotiated {
    pub protocol: Protocol,
    pub manager: Global,
    pub seat: Global,
}

impl Capabilities {
    pub fn negotiate(&self) -> io::Result<Negotiated> {
        let seat = match self.seats.as_slice() {
            [seat] if seat.version >= 1 => *seat,

            [] => {
                return Err(io::Error::other("No Wayland seat available"));
            }

            [_] => {
                return Err(io::Error::other("Unsupported Wayland seat version"));
            }

            _ => {
                return Err(io::Error::other(
                    "Multiple Wayland seats require explicit selection",
                ));
            }
        };

        let (protocol, manager) =
            if let Some(global) = self.ext.filter(|global| global.version >= 1) {
                (
                    Protocol::Ext,
                    Global {
                        name: global.name,
                        version: 1,
                    },
                )
            } else if let Some(global) = self.wlr.filter(|global| global.version >= 1) {
                (
                    Protocol::Wlr,
                    Global {
                        name: global.name,
                        version: global.version.min(2),
                    },
                )
            } else {
                return Err(io::Error::other(
                    "No supported Wayland data-control protocol",
                ));
            };

        Ok(Negotiated {
            protocol,
            manager,
            seat,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn global(name: u32, version: u32) -> Global {
        Global { name, version }
    }

    fn capabilities(ext: Option<u32>, wlr: Option<u32>) -> Capabilities {
        Capabilities {
            ext: ext.map(|version| global(2, version)),
            wlr: wlr.map(|version| global(3, version)),
            seats: vec![global(1, 9)],
        }
    }

    #[test]
    fn ext_preferred_when_both_available() {
        let result = capabilities(Some(1), Some(2)).negotiate().unwrap();

        assert_eq!(result.protocol, Protocol::Ext);
        assert_eq!(result.manager, global(2, 1));
    }

    #[test]
    fn ext_future_version_is_bounded() {
        let result = capabilities(Some(8), None).negotiate().unwrap();

        assert_eq!(result.manager.version, 1);
    }

    #[test]
    fn wlr_version_two_supported() {
        let result = capabilities(None, Some(2)).negotiate().unwrap();

        assert_eq!(result.protocol, Protocol::Wlr);
        assert_eq!(result.manager.version, 2);
    }

    #[test]
    fn wlr_version_one_supported() {
        let result = capabilities(None, Some(1)).negotiate().unwrap();

        assert_eq!(result.manager.version, 1);
    }

    #[test]
    fn wlr_future_version_is_bounded() {
        let result = capabilities(None, Some(7)).negotiate().unwrap();

        assert_eq!(result.manager.version, 2);
    }

    #[test]
    fn absent_protocol_rejected() {
        assert!(capabilities(None, None).negotiate().is_err());
    }

    #[test]
    fn unsupported_protocol_version_rejected() {
        assert!(capabilities(Some(0), Some(0)).negotiate().is_err());
    }

    #[test]
    fn unsupported_ext_permits_wlr() {
        let result = capabilities(Some(0), Some(2)).negotiate().unwrap();

        assert_eq!(result.protocol, Protocol::Wlr);
    }

    #[test]
    fn absent_seat_rejected() {
        let mut state = capabilities(Some(1), None);

        state.seats.clear();

        assert!(state.negotiate().is_err());
    }

    #[test]
    fn ambiguous_seats_rejected() {
        let mut state = capabilities(Some(1), None);

        state.seats.push(global(4, 9));

        assert!(state.negotiate().is_err());
    }

    #[test]
    fn unsupported_seat_rejected() {
        let mut state = capabilities(Some(1), None);

        state.seats[0].version = 0;

        assert!(state.negotiate().is_err());
    }
}
