//! Reads what Steam's own cache, `appcache/appinfo.vdf`, says about one app.
//!
//! Valve does not document this file and changes it now and then, so callers must do without it
//! when it cannot be read. Its numbers are little-endian:
//!
//! - a magic number, the universe, and where the table of key names starts;
//! - for each app its number, the size of the rest, [`APP_HEADER`] bytes of bookkeeping, and an
//!   object whose keys are positions in the table. An app numbered 0 ends the list;
//! - the table: how many names there are, then each one with a zero after it.

use std::{
    fs::File,
    io::{BufRead, BufReader, Error, ErrorKind, Read, Result, Seek, SeekFrom},
    path::Path,
};

use super::vdf::VdfValue;

/// The version Steam has written since June 2024.
const MAGIC: u32 = 0x0756_4429;
/// The state, change time, access token, change number and two checksums before an app's object.
const APP_HEADER: usize = 60;
/// Real apps stay far below this. It keeps a damaged file from exhausting the stack.
const MAX_DEPTH: usize = 64;

/// The app's object, or `None` when Steam knows nothing about it.
pub(super) fn read(path: &Path, app_id: u32) -> Result<Option<VdfValue>> {
    let mut file = BufReader::new(File::open(path)?);
    if read_u32(&mut file)? != MAGIC {
        return Err(damaged("unknown version"));
    }
    let _universe = read_u32(&mut file)?;
    let names_start = u64::from_le_bytes(read_array(&mut file)?);

    // The file can take up hundreds of megabytes, so everything about other apps is skipped.
    let size = loop {
        let found = read_u32(&mut file)?;
        if found == 0 {
            return Ok(None);
        }
        let size = read_u32(&mut file)?;
        if found == app_id {
            break size;
        }
        file.seek_relative(i64::from(size))?;
    };
    let mut app = Vec::new();
    file.by_ref().take(size.into()).read_to_end(&mut app)?;

    file.seek(SeekFrom::Start(names_start))?;
    let names = read_names(&mut file)?;
    let object = app.get(APP_HEADER..).ok_or_else(|| damaged("short app"))?;
    let object = read_object(&mut &*object, &names, 0)?;
    Ok(object.get("appinfo").cloned())
}

fn read_names(file: &mut impl BufRead) -> Result<Vec<String>> {
    let count = read_u32(file)?;
    (0..count).map(|_| read_text(file)).collect()
}

fn read_object(input: &mut &[u8], names: &[String], depth: usize) -> Result<VdfValue> {
    if depth > MAX_DEPTH {
        return Err(damaged("nested too deeply"));
    }
    let mut entries = Vec::new();
    loop {
        let [kind] = read_array(input)?;
        if kind == 8 {
            return Ok(VdfValue::Object(entries));
        }
        let name = names
            .get(read_u32(input)? as usize)
            .ok_or_else(|| damaged("unknown key"))?;
        let value = match kind {
            0 => read_object(input, names, depth + 1)?,
            1 => VdfValue::String(read_text(input)?),
            2 => VdfValue::String(i32::from_le_bytes(read_array(input)?).to_string()),
            3 => VdfValue::String(f32::from_le_bytes(read_array(input)?).to_string()),
            7 => VdfValue::String(u64::from_le_bytes(read_array(input)?).to_string()),
            10 => VdfValue::String(i64::from_le_bytes(read_array(input)?).to_string()),
            _ => return Err(damaged("unknown kind of value")),
        };
        entries.push((name.clone(), value));
    }
}

fn read_text(input: &mut impl BufRead) -> Result<String> {
    let mut text = Vec::new();
    input.read_until(0, &mut text)?;
    if text.pop() != Some(0) {
        return Err(damaged("unfinished text"));
    }
    Ok(String::from_utf8_lossy(&text).into_owned())
}

fn read_u32(input: &mut impl Read) -> Result<u32> {
    read_array(input).map(u32::from_le_bytes)
}

fn read_array<const N: usize>(input: &mut impl Read) -> Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn damaged(detail: &str) -> Error {
    Error::new(ErrorKind::InvalidData, detail)
}
