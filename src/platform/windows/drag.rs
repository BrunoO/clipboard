//! Outbound native drag-and-drop (OLE `DoDragDrop` + multi-format COM `IDataObject`).

#![allow(
    clippy::inline_always,
    reason = "windows #[implement] generates #[inline(always)] COM shim methods (from/as_interface_ref/as_impl_ptr) for CipherFormatEnumerator, CipherDataObject, and CipherDropSource; per-item allows do not cover macro-generated impls"
)]

use std::ffi::OsStr;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::OnceLock;

use windows::core::{implement, Error, Ref, Result as WinResult, BOOL, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC,
    DV_E_LINDEX, DV_E_TYMED, E_NOTIMPL, E_OUTOFMEMORY, E_UNEXPECTED, HGLOBAL, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{
    IAdviseSink, IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumFORMATETC_Impl, IEnumSTATDATA,
    DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL, TYMED_ISTREAM,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, CF_DIB,
    CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{
    SHCreateMemStream, FD_FILESIZE, FILEDESCRIPTORW, FILEGROUPDESCRIPTORW,
};

use super::super::{DragError, DragOutcome, DragPayload, DragPayloadKind};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CANCELMODE, WM_LBUTTONUP};

static NATIVE_DRAG_ACTIVE: AtomicBool = AtomicBool::new(false);
static NATIVE_DRAG_ENDED: AtomicBool = AtomicBool::new(false);

struct ActiveDragGuard;
impl Drop for ActiveDragGuard {
    fn drop(&mut self) {
        NATIVE_DRAG_ACTIVE.store(false, Ordering::Release);
        NATIVE_DRAG_ENDED.store(true, Ordering::Release);
    }
}

pub(super) fn is_native_drag_active() -> bool {
    NATIVE_DRAG_ACTIVE.load(Ordering::Acquire)
}

pub(super) fn take_native_drag_ended() -> bool {
    NATIVE_DRAG_ENDED.swap(false, Ordering::AcqRel)
}

fn cached_format(cache: &AtomicU32, name: &str) -> u16 {
    let cached = cache.load(Ordering::Relaxed);
    if cached != 0 {
        return u16::try_from(cached).unwrap_or(0);
    }
    let wide: Vec<u16> = OsStr::new(name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is a valid null-terminated UTF-16 string.
    let id = unsafe { RegisterClipboardFormatW(PCWSTR(wide.as_ptr())) };
    if id != 0 {
        cache.store(id, Ordering::Relaxed);
    }
    u16::try_from(id).unwrap_or(0)
}

fn cf_file_descriptor_w() -> u16 {
    static FMT: AtomicU32 = AtomicU32::new(0);
    cached_format(&FMT, "FileGroupDescriptorW")
}

fn cf_file_contents() -> u16 {
    static FMT: AtomicU32 = AtomicU32::new(0);
    cached_format(&FMT, "FileContents")
}

fn cf_inet_url_w() -> u16 {
    static FMT: AtomicU32 = AtomicU32::new(0);
    cached_format(&FMT, "UniformResourceLocatorW")
}

fn cf_png() -> u16 {
    static FMT: AtomicU32 = AtomicU32::new(0);
    cached_format(&FMT, "PNG")
}

fn cf_rtf() -> u16 {
    static FMT: AtomicU32 = AtomicU32::new(0);
    cached_format(&FMT, "Rich Text Format")
}

fn cf_html() -> u16 {
    static FMT: AtomicU32 = AtomicU32::new(0);
    cached_format(&FMT, "HTML Format")
}

fn alloc_hglobal(bytes: &[u8]) -> WinResult<HGLOBAL> {
    // SAFETY: `GlobalAlloc` + `GlobalLock` + `copy_nonoverlapping` + `GlobalUnlock`
    // copies `bytes` into a freshly allocated moveable global handle.
    unsafe {
        let hglobal = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let ptr = GlobalLock(hglobal);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hglobal));
            return Err(Error::from(E_OUTOFMEMORY));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(hglobal);
        Ok(hglobal)
    }
}

fn hglobal_stgmedium(bytes: &[u8], tymed: u32) -> WinResult<STGMEDIUM> {
    let hglobal = alloc_hglobal(bytes)?;
    Ok(STGMEDIUM {
        tymed,
        u: STGMEDIUM_0 { hGlobal: hglobal },
        pUnkForRelease: ManuallyDrop::new(None),
    })
}

fn utf16_nul_bytes(text: &str) -> Vec<u8> {
    let wide: Vec<u16> = OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut out = Vec::with_capacity(wide.len() * 2);
    for unit in wide {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

fn build_file_group_descriptor_hglobal(filename: &str, file_size: u64) -> WinResult<HGLOBAL> {
    let mut fgd = FILEGROUPDESCRIPTORW {
        cItems: 1,
        fgd: [FILEDESCRIPTORW::default(); 1],
    };
    let desc = &mut fgd.fgd[0];
    desc.dwFlags = u32::try_from(FD_FILESIZE.0).unwrap_or(0);
    desc.nFileSizeHigh = u32::try_from(file_size >> 32).unwrap_or(0);
    desc.nFileSizeLow = u32::try_from(file_size & 0xFFFF_FFFF).unwrap_or(0);

    let mut name_buf = [0_u16; 260];
    let max_chars = name_buf.len().saturating_sub(1);
    for (idx, unit) in OsStr::new(filename)
        .encode_wide()
        .take(max_chars)
        .enumerate()
    {
        name_buf[idx] = unit;
    }
    desc.cFileName = name_buf;

    let size = std::mem::size_of::<FILEGROUPDESCRIPTORW>();
    // SAFETY: `FILEGROUPDESCRIPTORW` is a plain-old-data C struct initialized via `Default`.
    let bytes = unsafe { std::slice::from_raw_parts((&raw const fgd).cast::<u8>(), size) };
    alloc_hglobal(bytes)
}

#[derive(Clone, Copy)]
struct FormatSpec {
    cf: u16,
    tymed: u32,
    lindex: i32,
}

impl FormatSpec {
    const fn new(cf: u16, tymed: u32, lindex: i32) -> Self {
        Self { cf, tymed, lindex }
    }

    const fn to_formatetc(self) -> FORMATETC {
        FORMATETC {
            cfFormat: self.cf,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: self.lindex,
            tymed: self.tymed,
        }
    }
}

#[implement(IEnumFORMATETC)]
struct CipherFormatEnumerator {
    formats: Vec<FormatSpec>,
    index: AtomicUsize,
}

impl IEnumFORMATETC_Impl for CipherFormatEnumerator_Impl {
    fn Next(&self, celt: u32, rgelt: *mut FORMATETC, pceltfetched: *mut u32) -> HRESULT {
        if rgelt.is_null() {
            return E_UNEXPECTED;
        }
        let requested = usize::try_from(celt).unwrap_or(0);
        let mut fetched = 0_usize;
        let mut cur = self.index.load(Ordering::Acquire);

        while fetched < requested && cur < self.formats.len() {
            // SAFETY: Caller guarantees `rgelt` points to at least `celt` `FORMATETC` slots.
            unsafe {
                rgelt.add(fetched).write(self.formats[cur].to_formatetc());
            }
            fetched += 1;
            cur += 1;
        }
        self.index.store(cur, Ordering::Release);

        if !pceltfetched.is_null() {
            // SAFETY: Caller passed a valid out-pointer.
            unsafe {
                *pceltfetched = u32::try_from(fetched).unwrap_or(0);
            }
        }
        if fetched == requested {
            S_OK
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> WinResult<()> {
        let skip = usize::try_from(celt).unwrap_or(0);
        let next = self.index.load(Ordering::Acquire).saturating_add(skip);
        if next <= self.formats.len() {
            self.index.store(next, Ordering::Release);
            Ok(())
        } else {
            self.index.store(self.formats.len(), Ordering::Release);
            Err(Error::from(S_FALSE))
        }
    }

    fn Reset(&self) -> WinResult<()> {
        self.index.store(0, Ordering::Release);
        Ok(())
    }

    fn Clone(&self) -> WinResult<IEnumFORMATETC> {
        Ok(CipherFormatEnumerator {
            formats: self.formats.clone(),
            index: AtomicUsize::new(self.index.load(Ordering::Acquire)),
        }
        .into())
    }
}

#[implement(IDataObject)]
pub(super) struct CipherDataObject {
    payload: DragPayload,
    dib_bytes: OnceLock<Option<Vec<u8>>>,
    formats: Vec<FormatSpec>,
    cf_fgd: u16,
    cf_contents: u16,
    cf_url: u16,
    cf_png: u16,
    cf_rtf: u16,
    cf_html: u16,
}

impl CipherDataObject {
    pub(super) fn new(payload: DragPayload) -> Self {
        let cf_fgd = cf_file_descriptor_w();
        let cf_contents = cf_file_contents();
        let cf_url = cf_inet_url_w();
        let cf_png = cf_png();
        let cf_rtf = cf_rtf();
        let cf_html = cf_html();

        let hglobal_tymed = u32::try_from(TYMED_HGLOBAL.0).unwrap_or(1);
        let istream_tymed = u32::try_from(TYMED_ISTREAM.0).unwrap_or(4);

        // Advertise in-memory paste formats FIRST, followed by lazy virtual-file formats.
        let mut formats = Vec::new();
        match payload.kind {
            DragPayloadKind::Url => {
                if cf_url != 0 && payload.url.is_some() {
                    formats.push(FormatSpec::new(cf_url, hglobal_tymed, -1));
                }
                if payload.text.is_some() {
                    formats.push(FormatSpec::new(CF_UNICODETEXT.0, hglobal_tymed, -1));
                }
                if cf_rtf != 0 && payload.formats.rtf.is_some() {
                    formats.push(FormatSpec::new(cf_rtf, hglobal_tymed, -1));
                }
                if cf_html != 0 && payload.formats.html.is_some() {
                    formats.push(FormatSpec::new(cf_html, hglobal_tymed, -1));
                }
            }
            DragPayloadKind::Text => {
                if payload.text.is_some() {
                    formats.push(FormatSpec::new(CF_UNICODETEXT.0, hglobal_tymed, -1));
                }
                if cf_rtf != 0 && payload.formats.rtf.is_some() {
                    formats.push(FormatSpec::new(cf_rtf, hglobal_tymed, -1));
                }
                if cf_html != 0 && payload.formats.html.is_some() {
                    formats.push(FormatSpec::new(cf_html, hglobal_tymed, -1));
                }
            }
            DragPayloadKind::Image => {
                if payload.png_bytes.is_some() {
                    if cf_png != 0 {
                        formats.push(FormatSpec::new(cf_png, hglobal_tymed, -1));
                    }
                    formats.push(FormatSpec::new(CF_DIB.0, hglobal_tymed, -1));
                }
            }
        }
        if cf_fgd != 0 && cf_contents != 0 {
            formats.push(FormatSpec::new(cf_fgd, hglobal_tymed, -1));
            formats.push(FormatSpec::new(cf_contents, istream_tymed, 0));
        }

        Self {
            payload,
            dib_bytes: OnceLock::new(),
            formats,
            cf_fgd,
            cf_contents,
            cf_url,
            cf_png,
            cf_rtf,
            cf_html,
        }
    }

    fn matches_format(&self, req: &FORMATETC) -> Result<FormatSpec, HRESULT> {
        if (req.dwAspect & DVASPECT_CONTENT.0) == 0 {
            return Err(DV_E_FORMATETC);
        }
        for &fmt in &self.formats {
            if fmt.cf == req.cfFormat {
                if fmt.cf == self.cf_contents && req.lindex != 0 && req.lindex != -1 {
                    return Err(DV_E_LINDEX);
                }
                if (req.tymed & fmt.tymed) == 0 {
                    return Err(DV_E_TYMED);
                }
                return Ok(fmt);
            }
        }
        Err(DV_E_FORMATETC)
    }
}

impl IDataObject_Impl for CipherDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> WinResult<STGMEDIUM> {
        if pformatetcin.is_null() {
            return Err(Error::from(DV_E_FORMATETC));
        }
        // SAFETY: Validated non-null input pointer from COM caller.
        let req = unsafe { *pformatetcin };
        self.matches_format(&req).map_err(Error::from)?;

        let hglobal_tymed = u32::try_from(TYMED_HGLOBAL.0).unwrap_or(1);
        let istream_tymed = u32::try_from(TYMED_ISTREAM.0).unwrap_or(4);

        if req.cfFormat == CF_UNICODETEXT.0 {
            let text = self
                .payload
                .text
                .as_deref()
                .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
            return hglobal_stgmedium(&utf16_nul_bytes(text), hglobal_tymed);
        }

        if self.cf_url != 0 && req.cfFormat == self.cf_url {
            let url = self
                .payload
                .url
                .as_deref()
                .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
            return hglobal_stgmedium(&utf16_nul_bytes(url), hglobal_tymed);
        }

        if self.cf_rtf != 0 && req.cfFormat == self.cf_rtf {
            let rtf = self
                .payload
                .formats
                .rtf
                .as_deref()
                .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
            return hglobal_stgmedium(rtf, hglobal_tymed);
        }

        if self.cf_html != 0 && req.cfFormat == self.cf_html {
            let html = self
                .payload
                .formats
                .html
                .as_deref()
                .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
            return hglobal_stgmedium(html, hglobal_tymed);
        }

        if self.cf_png != 0 && req.cfFormat == self.cf_png {
            let png = self
                .payload
                .png_bytes
                .as_deref()
                .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
            return hglobal_stgmedium(png, hglobal_tymed);
        }

        if req.cfFormat == CF_DIB.0 {
            let dib = self
                .dib_bytes
                .get_or_init(|| {
                    let png = self.payload.png_bytes.as_deref()?;
                    let (w, h, rgba) = crate::media::png_to_rgba(png).ok()?;
                    super::super::rgba_to_cf_dib(w, h, &rgba).ok()
                })
                .as_deref()
                .ok_or_else(|| Error::from(DV_E_FORMATETC))?;
            return hglobal_stgmedium(dib, hglobal_tymed);
        }

        if self.cf_fgd != 0 && req.cfFormat == self.cf_fgd {
            let file_size = u64::try_from(self.payload.file_bytes.len()).unwrap_or(0);
            let hglobal =
                build_file_group_descriptor_hglobal(&self.payload.suggested_filename, file_size)?;
            return Ok(STGMEDIUM {
                tymed: hglobal_tymed,
                u: STGMEDIUM_0 { hGlobal: hglobal },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }

        if self.cf_contents != 0 && req.cfFormat == self.cf_contents {
            // SAFETY: `SHCreateMemStream` copies the slice into a COM-managed memory stream.
            let stream = unsafe { SHCreateMemStream(Some(&self.payload.file_bytes)) }
                .ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
            return Ok(STGMEDIUM {
                tymed: istream_tymed,
                u: STGMEDIUM_0 {
                    pstm: ManuallyDrop::new(Some(stream)),
                },
                pUnkForRelease: ManuallyDrop::new(None),
            });
        }

        Err(Error::from(DV_E_FORMATETC))
    }

    fn GetDataHere(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *mut STGMEDIUM,
    ) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        if pformatetc.is_null() {
            return DV_E_FORMATETC;
        }
        // SAFETY: Validated non-null input pointer from COM caller.
        let req = unsafe { *pformatetc };
        match self.matches_format(&req) {
            Ok(_) => S_OK,
            Err(hr) => hr,
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if !pformatetcout.is_null() {
            // SAFETY: Caller passed a valid out-pointer.
            unsafe {
                (*pformatetcout).ptd = std::ptr::null_mut();
            }
        }
        windows::Win32::Foundation::DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn EnumFormatEtc(&self, dwdirection: u32) -> WinResult<IEnumFORMATETC> {
        let get_dir = u32::try_from(DATADIR_GET.0).unwrap_or(1);
        if dwdirection != get_dir {
            return Err(Error::from(E_NOTIMPL));
        }
        Ok(CipherFormatEnumerator {
            formats: self.formats.clone(),
            index: AtomicUsize::new(0),
        }
        .into())
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Ref<'_, IAdviseSink>,
    ) -> WinResult<u32> {
        Err(Error::from(E_NOTIMPL))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> WinResult<()> {
        Err(Error::from(E_NOTIMPL))
    }

    fn EnumDAdvise(&self) -> WinResult<IEnumSTATDATA> {
        Err(Error::from(E_NOTIMPL))
    }
}

#[implement(IDropSource)]
struct CipherDropSource;

impl IDropSource_Impl for CipherDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: MODIFIERKEYS_FLAGS) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

fn notify_main_window_pointer_released() {
    // `DoDragDrop` consumes `WM_LBUTTONUP` in its modal loop; notify our main
    // window so `winit`/`egui` cleanly releases primary pointer state.
    if let Some(hwnd) = super::cached_main_window().or_else(super::find_main_window) {
        // SAFETY: `hwnd` was validated with `IsWindow` and `PostMessageW` is non-blocking.
        unsafe {
            let _ = PostMessageW(hwnd, WM_CANCELMODE, 0, 0);
            let _ = PostMessageW(hwnd, WM_LBUTTONUP, 0, 0);
        }
    }
}

pub(super) fn start_native_drag(
    payload: DragPayload,
    _pointer_pos: eframe::egui::Pos2,
) -> Result<DragOutcome, DragError> {
    // SAFETY: `GetAsyncKeyState` / `OleInitialize` / `DoDragDrop` / `OleUninitialize`
    // run on the UI thread.
    unsafe {
        // Guard against stale `egui` pointer-down state re-entering `DoDragDrop`
        // after the physical left mouse button has already been released.
        let lbutton_down = (GetAsyncKeyState(i32::from(VK_LBUTTON)).cast_unsigned() & 0x8000) != 0;
        if !lbutton_down {
            notify_main_window_pointer_released();
            return Ok(DragOutcome::Cancelled);
        }

        let ole_init_ok = OleInitialize(None).is_ok();

        let hr = {
            let data_object: IDataObject = CipherDataObject::new(payload).into();
            let drop_source: IDropSource = CipherDropSource.into();
            let mut effect = DROPEFFECT_NONE;

            NATIVE_DRAG_ACTIVE.store(true, Ordering::Release);
            let _active_guard = ActiveDragGuard;
            DoDragDrop(&data_object, &drop_source, DROPEFFECT_COPY, &raw mut effect)
        };

        if ole_init_ok {
            OleUninitialize();
        }

        notify_main_window_pointer_released();

        if hr == DRAGDROP_S_DROP {
            Ok(DragOutcome::Completed)
        } else if hr == DRAGDROP_S_CANCEL {
            Ok(DragOutcome::Cancelled)
        } else {
            Err(DragError::Platform(format!(
                "Windows OLE DoDragDrop failed (HRESULT 0x{:08X})",
                hr.0
            )))
        }
    }
}
