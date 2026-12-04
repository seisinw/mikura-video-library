//! Move a file to the Recycle Bin, and never delete it permanently.
//!
//! `IFileOperation` with `FOF_ALLOWUNDO` silently deletes a file for good when
//! it cannot be recycled (too big for the bin's quota, bin turned off, network
//! drive, no write access to `$Recycle.Bin`) if no UI is allowed. The progress
//! sink below aborts such an item before it is deleted, so the caller gets an
//! error instead and the file stays where it was.

use std::cell::Cell;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::{implement, ComObject, Ref, Result as WinResult, HRESULT, PCWSTR};
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION,
    FOF_NOERRORUI, FOF_SILENT, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};

/// What happened to the one item we queued.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Outcome {
    Pending,
    /// Windows would have deleted it permanently; we refused.
    NotRecyclable,
    Done(i32),
}

#[implement(IFileOperationProgressSink)]
struct Sink {
    outcome: Cell<Outcome>,
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> WinResult<()> {
        Ok(())
    }
    fn FinishOperations(&self, _hr: HRESULT) -> WinResult<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _f: u32, _i: Ref<'_, IShellItem>, _n: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _f: u32,
        _i: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _ni: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _f: u32,
        _i: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _f: u32,
        _i: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _ni: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _f: u32,
        _i: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _f: u32,
        _i: Ref<'_, IShellItem>,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _ni: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, flags: u32, _i: Ref<'_, IShellItem>) -> WinResult<()> {
        // The flag is missing exactly when the item would be destroyed rather than recycled.
        if flags & (TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32) == 0 {
            self.outcome.set(Outcome::NotRecyclable);
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _f: u32,
        _i: Ref<'_, IShellItem>,
        hr: HRESULT,
        _ni: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        if self.outcome.get() == Outcome::Pending {
            self.outcome.set(Outcome::Done(hr.0));
        }
        Ok(())
    }
    fn PreNewItem(&self, _f: u32, _d: Ref<'_, IShellItem>, _n: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _f: u32,
        _d: Ref<'_, IShellItem>,
        _n: &PCWSTR,
        _t: &PCWSTR,
        _a: u32,
        _hr: HRESULT,
        _ni: Ref<'_, IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _t: u32, _s: u32) -> WinResult<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> WinResult<()> {
        Ok(())
    }
}

/// Move `path` to the Recycle Bin. Errors (and leaves the file alone) when it cannot be recycled.
pub fn recycle(path: &Path) -> Result<(), String> {
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = unsafe { recycle_inner(path) };
    if hr.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

unsafe fn recycle_inner(path: &Path) -> Result<(), String> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let item: IShellItem =
        SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).map_err(|e| e.message())?;
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(|e| e.message())?;
    op.SetOperationFlags(FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI)
        .map_err(|e| e.message())?;
    let sink = ComObject::new(Sink { outcome: Cell::new(Outcome::Pending) });
    let sink_if: IFileOperationProgressSink = sink.to_interface();
    let cookie = op.Advise(&sink_if).map_err(|e| e.message())?;
    let queued = op.DeleteItem(&item, None);
    let performed = queued.and_then(|_| op.PerformOperations());
    let _ = op.Unadvise(cookie);
    match sink.outcome.get() {
        Outcome::NotRecyclable => {
            Err("このファイルはごみ箱に入れられません（ごみ箱の容量を超えている、ごみ箱が無効、ネットワーク上のファイルなど）。ファイルは削除していません。".into())
        }
        Outcome::Done(hr) if hr < 0 => Err(windows::core::Error::from(HRESULT(hr)).message()),
        Outcome::Done(_) => Ok(()),
        Outcome::Pending => match performed {
            Err(e) => Err(e.message()),
            Ok(()) if op.GetAnyOperationsAborted().map(|b| b.as_bool()).unwrap_or(true) => {
                Err("削除が中断されました。".into())
            }
            Ok(()) => Err("削除が行われませんでした。".into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::recycle;

    /// Moves a scratch file to the real Recycle Bin, so it only runs on request:
    /// `cargo test --release -- --ignored recycle_scratch_file`.
    #[test]
    #[ignore]
    fn recycle_scratch_file() {
        let dir = std::env::var_os("MIKURA_RECYCLE_TEST_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let p = dir.join("mikura-recycle-test.txt");
        std::fs::write(&p, b"test").unwrap();
        let r = recycle(&p);
        println!("recycle {}: {:?}; still exists: {}", p.display(), r, p.exists());
        if r.is_err() {
            assert!(p.exists(), "a failed recycle must leave the file in place");
            let _ = std::fs::remove_file(&p);
        } else {
            assert!(!p.exists());
        }
    }
}
