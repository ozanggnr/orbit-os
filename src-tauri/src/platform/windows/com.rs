//! All COM and GDI calls of the providers. Each function enters its own apartment, so it can run on
//! any thread.
#![deny(clippy::undocumented_unsafe_blocks)]

use std::mem::size_of;

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, STGM_READ,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, ILFree, IShellItem, IShellItemImageFactory, IShellLinkW,
    SHCreateItemFromParsingName, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
    ShellLink, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_BIGGERSIZEOK,
    SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::platform::{AppEntry, PlatformError};

/// Upper limit of one enumeration.
const MAX_APPS: usize = 4_000;
/// Largest icon edge that is accepted from the system.
const MAX_EDGE: i32 = 512;

/// Pixels as Windows gives them: blue, green, red, alpha, top row first.
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

fn refused<E>(_: E) -> PlatformError {
    PlatformError::Refused
}

/// Leaves the apartment again, if this call entered it.
struct Apartment(bool);

impl Apartment {
    fn enter() -> Self {
        // SAFETY: no pointers. Every successful call is balanced in `drop`.
        let result =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self(result.is_ok())
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful `CoInitializeEx` of this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn item(name: &str) -> Result<IShellItem, PlatformError> {
    // SAFETY: the string lives for the call.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None) }.map_err(refused)
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the system allocates the string; it is copied and then freed with the matching call.
    unsafe {
        let text: PWSTR = item.GetDisplayName(kind).ok()?;
        let owned = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        owned
    }
}

pub fn apps_in(folder: &str) -> Result<Vec<AppEntry>, PlatformError> {
    let _apartment = Apartment::enter();
    // SAFETY: the interfaces live until the end of the block, and `batch` is a live array.
    unsafe {
        let items: IEnumShellItems = item(folder)?
            .BindToHandler(None, &BHID_EnumItems)
            .map_err(refused)?;
        let mut apps = Vec::new();
        while apps.len() < MAX_APPS {
            let mut batch: [Option<IShellItem>; 32] = std::array::from_fn(|_| None);
            let mut fetched = 0;
            items
                .Next(&mut batch, Some(&mut fetched))
                .map_err(refused)?;
            if fetched == 0 {
                break;
            }
            apps.extend(batch.iter().flatten().filter_map(|item| {
                Some(AppEntry {
                    id: display_name(item, SIGDN_PARENTRELATIVEPARSING)?,
                    name: display_name(item, SIGDN_NORMALDISPLAY)?,
                })
            }));
        }
        Ok(apps)
    }
}

/// What a shortcut file points to: the program path and the arguments it passes. Nothing is launched.
/// `None` when the file is not a readable shortcut or has no file target (a Store app link, for example).
pub fn shortcut_target(lnk: &str) -> Option<(String, String)> {
    let _apartment = Apartment::enter();
    // SAFETY: the interfaces live until the end of the block; the buffers hold the lengths passed with them and
    // the find-data pointer may be null. The shortcut is only loaded, never resolved or run.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = windows::core::Interface::cast(&link).ok()?;
        file.Load(&HSTRING::from(lnk), STGM_READ).ok()?;
        let mut path = [0u16; 520];
        link.GetPath(&mut path, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 0)
            .ok()?;
        let mut args = [0u16; 1_024];
        let _ = link.GetArguments(&mut args);
        let text = |units: &[u16]| {
            let end = units
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(units.len());
            String::from_utf16_lossy(&units[..end])
        };
        let target = text(&path);
        (!target.is_empty()).then(|| (target, text(&args)))
    }
}

/// Runs the default action of a shell name or an existing folder. No parameters are ever passed.
pub fn open(target: &str) -> Result<(), PlatformError> {
    let _apartment = Apartment::enter();
    // SAFETY: the strings live for the call.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Documented: values above 32 mean success.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(PlatformError::Refused)
    }
}

pub fn select_in_explorer(path: &str) -> Result<(), PlatformError> {
    let _apartment = Apartment::enter();
    let mut list: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `list` receives an allocation that is freed below with `ILFree`.
    unsafe {
        SHParseDisplayName(&HSTRING::from(path), None, &mut list, 0, None).map_err(refused)?;
        let result = SHOpenFolderAndSelectItems(list, None, 0).map_err(refused);
        ILFree(Some(list));
        result
    }
}

/// Deletes the GDI bitmap when it goes out of scope.
struct OwnedBitmap(HBITMAP);

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to us and is deleted once.
        let _ = unsafe { DeleteObject(HGDIOBJ(self.0 .0)) };
    }
}

pub fn icon(name: &str, edge: i32) -> Result<Bitmap, PlatformError> {
    let _apartment = Apartment::enter();
    let factory: IShellItemImageFactory = {
        // SAFETY: the string lives for the call.
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None) }.map_err(refused)?
    };
    let size = SIZE { cx: edge, cy: edge };
    // SAFETY: returns a bitmap that the caller owns.
    let bitmap = unsafe { factory.GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) };
    pixels(&OwnedBitmap(bitmap.map_err(refused)?))
}

fn pixels(bitmap: &OwnedBitmap) -> Result<Bitmap, PlatformError> {
    let mut shape = BITMAP::default();
    // SAFETY: `shape` is a live BITMAP and its size is passed.
    let written = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0 .0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut shape).cast()),
        )
    };
    let (width, height) = (shape.bmWidth, shape.bmHeight.abs());
    if written == 0 || !(1..=MAX_EDGE).contains(&width) || !(1..=MAX_EDGE).contains(&height) {
        return Err(PlatformError::Refused);
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: the top row comes first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // Both edges are at most MAX_EDGE, so this cannot overflow.
    let mut buffer = vec![0u8; (width * height * 4) as usize];
    // SAFETY: `buffer` holds `height` rows of `width` 32-bit pixels, which is what `info` asks for.
    // The device context is released right after.
    let rows = unsafe {
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen,
            bitmap.0,
            0,
            height as u32,
            Some(buffer.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        rows
    };
    if rows != height {
        return Err(PlatformError::Refused);
    }
    Ok(Bitmap {
        width: width as u32,
        height: height as u32,
        pixels: buffer,
    })
}
