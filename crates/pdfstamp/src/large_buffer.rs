#![forbid(unsafe_code)]

use crate::error::{Error, ErrorCode};

#[derive(Debug, thiserror::Error)]
#[error("{0}バイトの領域を確保できません。")]
pub(crate) struct AllocationError(pub(crate) u64);

impl From<AllocationError> for Error {
    fn from(error: AllocationError) -> Self {
        Self::with_detail(ErrorCode::OutOfMemory, error.to_string())
    }
}

pub(crate) fn allocate(length: u64) -> Result<Vec<u8>, AllocationError> {
    #[cfg(test)]
    if FAIL_AFTER.with(|slot| match slot.get() {
        Some(remaining) => {
            slot.set(remaining.checked_sub(1));
            remaining == 0
        }
        None => false,
    }) {
        return Err(AllocationError(length));
    }
    let capacity = usize::try_from(length).map_err(|_| AllocationError(length))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(capacity)
        .map_err(|_| AllocationError(length))?;
    Ok(bytes)
}

#[cfg(test)]
thread_local! {
    static FAIL_AFTER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn fail_after(allocations: usize) {
    FAIL_AFTER.with(|slot| slot.set(Some(allocations)));
}
