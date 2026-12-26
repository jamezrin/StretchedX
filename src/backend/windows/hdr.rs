//! Windows HDR preferences. The older Advanced Color switch can also change wide color gamut.

use windows::Win32::{
    Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_TYPE,
        DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo,
    },
    Foundation::{ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED},
};

use super::display_config::active_target;
use crate::{backend::hdr::HdrControl, error::AppError};

// The pinned windows crate predates these two packets from the Windows SDK's wingdi.h.
// Keep the full layout, including the output fields we don't use.
const GET_ADVANCED_COLOR_INFO_2: DISPLAYCONFIG_DEVICE_INFO_TYPE =
    DISPLAYCONFIG_DEVICE_INFO_TYPE(15);
const SET_HDR_STATE: DISPLAYCONFIG_DEVICE_INFO_TYPE = DISPLAYCONFIG_DEVICE_INFO_TYPE(16);
const LIMITED_BY_POLICY: u32 = 1 << 3;
const HDR_SUPPORTED: u32 = 1 << 4;
const HDR_USER_ENABLED: u32 = 1 << 5;

#[repr(C)]
#[derive(Default)]
struct AdvancedColorInfo2 {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    flags: u32,
    color_encoding: i32,
    bits_per_channel: u32,
    active_color_mode: i32,
}

#[repr(C)]
struct SetHdrState {
    header: DISPLAYCONFIG_DEVICE_INFO_HEADER,
    enable_hdr: u32,
}

const _: () = assert!(size_of::<AdvancedColorInfo2>() == 36);
const _: () = assert!(size_of::<SetHdrState>() == 24);

fn header<T>(
    display_id: &str,
    kind: DISPLAYCONFIG_DEVICE_INFO_TYPE,
) -> Result<DISPLAYCONFIG_DEVICE_INFO_HEADER, AppError> {
    let (adapter, id) = active_target(display_id)?;
    Ok(DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: kind,
        size: size_of::<T>() as u32,
        adapterId: adapter,
        id,
    })
}

pub struct WindowsHdr;

impl HdrControl for WindowsHdr {
    fn read(&self, display_id: &str) -> Result<Option<bool>, AppError> {
        let mut info = AdvancedColorInfo2 {
            header: header::<AdvancedColorInfo2>(display_id, GET_ADVANCED_COLOR_INFO_2)?,
            ..Default::default()
        };
        // SAFETY: The initialized packet begins with the requested header and is writable
        // for its advertised size until the call returns.
        let result = unsafe { DisplayConfigGetDeviceInfo((&raw mut info).cast()) };
        if result == ERROR_INVALID_PARAMETER.0 as i32 || result == ERROR_NOT_SUPPORTED.0 as i32 {
            return Ok(None);
        }
        if result != 0 {
            return Err(AppError::backend(
                "hdr_read_failed",
                "Windows could not read the HDR setting.",
                Some(i64::from(result)),
            ));
        }
        // Save what the user chose, even if the current signal isn't carrying HDR.
        Ok(
            (info.flags & (HDR_SUPPORTED | LIMITED_BY_POLICY) == HDR_SUPPORTED)
                .then_some(info.flags & HDR_USER_ENABLED != 0),
        )
    }

    fn set(&self, display_id: &str, enabled: bool) -> Result<(), AppError> {
        let packet = SetHdrState {
            header: header::<SetHdrState>(display_id, SET_HDR_STATE)?,
            enable_hdr: u32::from(enabled),
        };
        // SAFETY: The packet begins with the HDR header and has all reserved bits clear.
        let result = unsafe { DisplayConfigSetDeviceInfo((&raw const packet).cast()) };
        if result != 0 {
            return Err(AppError::backend(
                "hdr_set_failed",
                "Windows could not change the HDR setting.",
                Some(i64::from(result)),
            ));
        }
        Ok(())
    }
}
