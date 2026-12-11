//! Native clipboard backend policy.
//!
//! Graphical interoperability belongs to optional
//! adapters, not native clipboard storage.

use std::ffi::OsString;
use std::io::{self, Write};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn validate_backend(name: &OsString) -> io::Result<()> {
    match name.to_str() {
        Some("native" | "auto") => Ok(()),

        Some("xclip" | "xsel" | "wl-copy" | "pbcopy") => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Legacy graphical backend is not part of the native engine; an optional interoperability adapter is required",
        )),

        _ => Err(invalid("Unknown clipboard backend")),
    }
}

/// Remove backend policy options before source dispatch.
///
/// Option operands and command arguments are retained
/// without interpreting them as backend selectors.
pub fn resolve(arguments: &[OsString]) -> io::Result<(Vec<OsString>, bool)> {
    let mut forwarded = Vec::new();

    let mut selected = false;
    let mut report = false;

    let mut index = 0;

    while index < arguments.len() {
        let argument = &arguments[index];

        match argument.to_str() {
            Some("--") => {
                forwarded.extend_from_slice(&arguments[index..]);

                break;
            }

            Some("--backend") => {
                if selected {
                    return Err(invalid("Duplicate backend selector"));
                }

                let backend = arguments
                    .get(index + 1)
                    .ok_or_else(|| invalid("Missing backend name"))?;

                validate_backend(backend)?;

                selected = true;

                index += 2;

                continue;
            }

            Some("--backends") => {
                if report {
                    return Err(invalid("Duplicate backend report request"));
                }

                report = true;
            }

            Some("--batch" | "--store" | "--selection" | "--mime" | "--id" | "--to") => {
                let value = arguments
                    .get(index + 1)
                    .ok_or_else(|| invalid("Missing option operand"))?;

                forwarded.push(argument.clone());
                forwarded.push(value.clone());

                index += 2;

                continue;
            }

            Some("--representation") => {
                let declaration = arguments
                    .get(index + 1)
                    .ok_or_else(|| invalid("Missing representation MIME type"))?;

                let file = arguments
                    .get(index + 2)
                    .ok_or_else(|| invalid("Missing representation file"))?;

                forwarded.push(argument.clone());
                forwarded.push(declaration.clone());
                forwarded.push(file.clone());

                index += 3;

                continue;
            }

            _ => forwarded.push(argument.clone()),
        }

        index += 1;
    }

    if report && !forwarded.is_empty() {
        return Err(invalid(
            "Backend report cannot be combined with a capture operation",
        ));
    }

    Ok((forwarded, report))
}

pub fn report() -> io::Result<()> {
    let mut output = io::stderr().lock();

    writeln!(output, "CatCopy backend report")?;
    writeln!(output)?;
    writeln!(output, "Native backend: available")?;
    writeln!(output, "Selected auto backend: native")?;
    writeln!(output, "Graphical session required: no")?;
    writeln!(output, "External clipboard utility required: no")?;
    writeln!(output, "Resident clipboard service required: no")?;
    writeln!(output)?;
    writeln!(output, "Legacy graphical backends:")?;
    writeln!(output, "  xclip: not integrated")?;
    writeln!(output, "  xsel: not integrated")?;
    writeln!(output, "  wl-copy: not integrated")?;
    writeln!(output, "  pbcopy: not integrated")?;
    writeln!(output)?;
    writeln!(output, "Environment (informational only):")?;

    for name in [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_SESSION_TYPE",
        "CATCOPY_STORE",
        "CATCOPY_PRIORITY",
    ] {
        let value = std::env::var_os(name);

        // Debug formatting escapes control characters
        // in arbitrary environment values.
        match value {
            Some(value) => {
                writeln!(output, "  {name}={value:?}")?;
            }

            None => {
                writeln!(output, "  {name}=unset")?;
            }
        }
    }

    writeln!(output)?;
    writeln!(
        output,
        "CATCOPY_PRIORITY does not override native backend selection."
    )?;

    writeln!(
        output,
        "Storage accessibility is checked when an operation opens the store."
    )?;

    output.flush()
}
