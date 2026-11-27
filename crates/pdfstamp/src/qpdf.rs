use std::ffi::{CStr, c_int};
use std::marker::PhantomData;
use std::ptr::{self, NonNull};
use std::slice;

use qpdf_sys as ffi;

use crate::error::{Error, ErrorCode};
use crate::large_buffer::{self, AllocationError};

#[derive(Debug, thiserror::Error)]
pub(crate) enum Failure {
    #[error("{detail}")]
    Operation {
        code: Option<ffi::qpdf_error_code_e>,
        detail: String,
    },
    #[error(transparent)]
    Allocation(#[from] AllocationError),
}

impl Failure {
    pub(crate) fn new(detail: impl Into<String>) -> Self {
        Self::Operation {
            code: None,
            detail: detail.into(),
        }
    }
}

impl From<Failure> for Error {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Allocation(error) => error.into(),
            error => Self::with_detail(ErrorCode::PdfProcessingFailed, error.to_string()),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ReadError {
    pub(crate) encrypted: bool,
    pub(crate) failure: Failure,
}

// Owns a qpdf context, which may not be shared across threads.
struct Handle<'a> {
    raw: NonNull<ffi::_qpdf_data>,
    // qpdf can borrow the input until this handle's cleanup.
    _input: PhantomData<&'a [u8]>,
}

impl Drop for Handle<'_> {
    fn drop(&mut self) {
        let mut raw = self.raw.as_ptr();
        // SAFETY: This is the owned pointer returned by qpdf_init.
        unsafe { ffi::qpdf_cleanup(&mut raw) };
    }
}

impl Handle<'_> {
    fn new() -> Result<Self, Failure> {
        // SAFETY: These calls initialize and configure an independent qpdf context.
        unsafe {
            let raw = ffi::qpdf_init();
            let handle =
                NonNull::new(raw).ok_or_else(|| Failure::new("qpdf を初期化できません。"))?;
            ffi::qpdf_silence_errors(raw);
            ffi::qpdf_set_suppress_warnings(raw, ffi::QPDF_TRUE as _);
            Ok(Self {
                raw: handle,
                _input: PhantomData,
            })
        }
    }

    fn take_error(&self) -> Option<Failure> {
        let raw = self.raw.as_ptr();
        // SAFETY: The error belongs to this live context and its text is copied immediately.
        unsafe {
            let error = ffi::qpdf_get_error(raw);
            if error.is_null() {
                return None;
            }
            Some(Failure::Operation {
                code: Some(ffi::qpdf_get_error_code(raw, error)),
                detail: diagnostic(raw, error),
            })
        }
    }

    fn check(&self, status: c_int) -> Result<(), Failure> {
        match self.take_error() {
            Some(error) => Err(error),
            None if status as u32 & ffi::QPDF_ERRORS != 0 => {
                Err(Failure::new("qpdf の処理に失敗しました。"))
            }
            None => Ok(()),
        }
    }

    fn call<T>(&self, action: impl FnOnce(ffi::qpdf_data) -> T) -> Result<T, Failure> {
        let result = action(self.raw.as_ptr());
        self.check(0)?;
        Ok(result)
    }

    fn status(&self, action: impl FnOnce(ffi::qpdf_data) -> c_int) -> Result<(), Failure> {
        self.check(action(self.raw.as_ptr()))
    }

    fn object(
        &self,
        action: impl FnOnce(ffi::qpdf_data) -> ffi::qpdf_oh,
    ) -> Result<Object<'_>, Failure> {
        let id = action(self.raw.as_ptr());
        // Own the object handle before checking for errors so it is released even on failure.
        let object = (id != 0).then(|| Object { handle: self, id });
        self.check(0)?;
        object.ok_or_else(|| Failure::new("qpdf がオブジェクトを返しませんでした。"))
    }
}

/// A document borrows its input because qpdf reads objects and streams lazily.
pub(crate) struct Document<'a> {
    // Drop the destination context before the source of any copied streams.
    handle: Handle<'a>,
    source: Option<Box<Document<'a>>>,
}

impl<'a> Document<'a> {
    #[cfg(test)]
    pub(crate) fn empty() -> Result<Self, Failure> {
        let handle = Handle::new()?;
        // SAFETY: The handle is a fresh qpdf context with no input buffer.
        handle.status(|raw| unsafe { ffi::qpdf_empty_pdf(raw) })?;
        Ok(Self {
            handle,
            source: None,
        })
    }

    pub(crate) fn read(bytes: &'a [u8], description: &CStr) -> Result<Self, ReadError> {
        let handle = Handle::new().map_err(|failure| ReadError {
            encrypted: false,
            failure,
        })?;
        // SAFETY: qpdf borrows the bytes for the life of the handle and copies the description.
        let status = handle.status(|raw| unsafe {
            ffi::qpdf_read_memory(
                raw,
                description.as_ptr(),
                bytes.as_ptr().cast(),
                bytes.len() as _,
                c"".as_ptr(),
            )
        });
        if let Err(failure) = status {
            // SAFETY: qpdf provides this flag even when encryption makes reading fail.
            let encrypted = matches!(
                failure,
                Failure::Operation {
                    code: Some(ffi::qpdf_error_code_e_qpdf_e_password),
                    ..
                }
            ) || unsafe { ffi::qpdf_is_encrypted(handle.raw.as_ptr()) != 0 };
            return Err(ReadError { encrypted, failure });
        }
        Ok(Self {
            handle,
            source: None,
        })
    }

    pub(crate) fn encrypted(&self) -> Result<bool, Failure> {
        // SAFETY: This document has been initialized.
        self.handle
            .call(|raw| unsafe { ffi::qpdf_is_encrypted(raw) != 0 })
    }

    pub(crate) fn warnings(&self) -> impl Iterator<Item = String> + '_ {
        let raw = self.handle.raw.as_ptr();
        std::iter::from_fn(move || {
            // SAFETY: Get one diagnostic from the live context and copy its text immediately.
            unsafe {
                let warning = ffi::qpdf_next_warning(raw);
                (!warning.is_null()).then(|| diagnostic(raw, warning))
            }
        })
    }

    pub(crate) fn page_count(&self) -> Result<usize, Failure> {
        // SAFETY: This document has been initialized.
        let count = self
            .handle
            .call(|raw| unsafe { ffi::qpdf_get_num_pages(raw) })?;
        count
            .try_into()
            .map_err(|_| Failure::new("qpdf がページ数を返しませんでした。"))
    }

    pub(crate) fn page(&self, index: usize) -> Result<Object<'_>, Failure> {
        // SAFETY: qpdf handles an out-of-range index without dereferencing it.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_get_page_n(raw, index) })
    }

    pub(crate) fn root(&self) -> Result<Object<'_>, Failure> {
        // SAFETY: This document has been initialized.
        self.handle.object(|raw| unsafe { ffi::qpdf_get_root(raw) })
    }

    pub(crate) fn trailer(&self) -> Result<Object<'_>, Failure> {
        // SAFETY: This document has been initialized.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_get_trailer(raw) })
    }

    pub(crate) fn push_inherited_attributes(&self) -> Result<(), Failure> {
        // SAFETY: This document has been initialized.
        self.handle
            .status(|raw| unsafe { ffi::qpdf_push_inherited_attributes_to_page(raw) })
    }

    pub(crate) fn array(&self) -> Result<Object<'_>, Failure> {
        // SAFETY: The returned handle belongs to this context.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_oh_new_array(raw) })
    }

    pub(crate) fn dictionary(&self) -> Result<Object<'_>, Failure> {
        // SAFETY: The returned handle belongs to this context.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_oh_new_dictionary(raw) })
    }

    pub(crate) fn name(&self, name: &CStr) -> Result<Object<'_>, Failure> {
        // SAFETY: qpdf copies the NUL-terminated name.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_oh_new_name(raw, name.as_ptr()) })
    }

    pub(crate) fn parse(&self, expression: &CStr) -> Result<Object<'_>, Failure> {
        // SAFETY: The expression is NUL-terminated and only needed for this call.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_oh_parse(raw, expression.as_ptr()) })
    }

    pub(crate) fn stream(&self, bytes: &[u8]) -> Result<Object<'_>, Failure> {
        // SAFETY: The returned handles are distinct and belong to this context.
        let stream = self
            .handle
            .object(|raw| unsafe { ffi::qpdf_oh_new_stream(raw) })?;
        let null = self
            .handle
            .object(|raw| unsafe { ffi::qpdf_oh_new_null(raw) })?;
        // SAFETY: qpdf copies the byte slice during the call. All handles belong to raw.
        self.handle.call(|raw| unsafe {
            ffi::qpdf_oh_replace_stream_data(
                raw,
                stream.id,
                bytes.as_ptr(),
                bytes.len(),
                null.id,
                null.id,
            )
        })?;
        Ok(stream)
    }

    /// Attach the source before copying objects. A copied stream can still refer to the source
    /// context and input buffer when the destination is written.
    pub(crate) fn attach_source(&mut self, source: Document<'a>) -> Result<(), Failure> {
        if self.source.is_some() {
            return Err(Failure::new("透かしのコピー元はすでに設定されています。"));
        }
        self.source = Some(Box::new(source));
        Ok(())
    }

    pub(crate) fn source(&self) -> Result<&Self, Failure> {
        self.source
            .as_deref()
            .ok_or_else(|| Failure::new("透かしのコピー元がありません。"))
    }

    pub(crate) fn copy_foreign(&self, object: &Object<'_>) -> Result<Object<'_>, Failure> {
        let source = self.source()?;
        object.require_context(&source.handle)?;
        // SAFETY: The foreign handle belongs to the attached source, which outlives this copy.
        self.handle.object(|raw| unsafe {
            ffi::qpdf_oh_copy_foreign_object(raw, source.handle.raw.as_ptr(), object.id)
        })
    }

    pub(crate) fn write_r6(&self, encryption: R6<'_>) -> Result<Vec<u8>, Failure> {
        self.write(Some(encryption))
    }

    fn write(&self, encryption: Option<R6<'_>>) -> Result<Vec<u8>, Failure> {
        // SAFETY: This document is initialized and the requested writer stores its output in memory.
        self.handle
            .status(|raw| unsafe { ffi::qpdf_init_write_memory(raw) })?;
        self.handle
            .call(|raw| unsafe { ffi::qpdf_set_compress_streams(raw, 1) })?;
        if let Some(options) = encryption {
            let permissions = options.permissions;
            let print = if permissions.print_high_res {
                ffi::qpdf_r3_print_e_qpdf_r3p_full
            } else {
                ffi::qpdf_r3_print_e_qpdf_r3p_none
            };
            // SAFETY: Both passwords are NUL-terminated and only needed during the call.
            self.handle.call(|raw| unsafe {
                ffi::qpdf_set_r6_encryption_parameters2(
                    raw,
                    options.user.as_ptr(),
                    options.owner.as_ptr(),
                    c_int::from(options.accessibility),
                    c_int::from(permissions.extract),
                    c_int::from(permissions.assemble),
                    c_int::from(permissions.annotate),
                    c_int::from(permissions.fill_forms),
                    c_int::from(permissions.modify_other),
                    print,
                    c_int::from(options.encrypt_metadata),
                )
            })?;
        }
        self.handle.status(|raw| unsafe { ffi::qpdf_write(raw) })?;
        // SAFETY: The successful memory write owns a buffer until cleanup or writer reinitialization.
        let bytes = self.handle.call(|raw| unsafe {
            let len = ffi::qpdf_get_buffer_length(raw);
            copy_buffer(ffi::qpdf_get_buffer(raw), len)
        })??;
        if bytes.is_empty() {
            return Err(Failure::new("qpdf の出力が空でした。"));
        }
        Ok(bytes)
    }

    #[cfg(test)]
    pub(crate) fn write_unencrypted(&self) -> Result<Vec<u8>, Failure> {
        self.write(None)
    }

    pub(crate) fn protection_permissions(&self) -> Result<Permissions, Failure> {
        // SAFETY: Each function reads the permissions of this initialized document.
        let flag = |query: unsafe extern "C" fn(ffi::qpdf_data) -> ffi::QPDF_BOOL| {
            self.handle.call(|raw| unsafe { query(raw) != 0 })
        };
        Ok(Permissions {
            print_high_res: flag(ffi::qpdf_allow_print_high_res)?,
            extract: flag(ffi::qpdf_allow_extract_all)?,
            assemble: flag(ffi::qpdf_allow_modify_assembly)?,
            annotate: flag(ffi::qpdf_allow_modify_annotation)?,
            fill_forms: flag(ffi::qpdf_allow_modify_form)?,
            modify_other: flag(ffi::qpdf_allow_modify_other)?,
        })
    }
}

pub(crate) struct R6<'a> {
    pub(crate) user: &'a CStr,
    pub(crate) owner: &'a CStr,
    pub(crate) accessibility: bool,
    pub(crate) permissions: Permissions,
    pub(crate) encrypt_metadata: bool,
}

pub(crate) struct Permissions {
    pub(crate) print_high_res: bool,
    pub(crate) extract: bool,
    pub(crate) assemble: bool,
    pub(crate) annotate: bool,
    pub(crate) fill_forms: bool,
    pub(crate) modify_other: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Null,
    Array,
    Dictionary,
    Stream,
    Other,
}

/// An object handle is valid only in the context that allocated it.
pub(crate) struct Object<'a> {
    handle: &'a Handle<'a>,
    id: ffi::qpdf_oh,
}

impl Drop for Object<'_> {
    fn drop(&mut self) {
        // SAFETY: This object uniquely owns the C handle and borrows its live context.
        unsafe { ffi::qpdf_oh_release(self.handle.raw.as_ptr(), self.id) };
    }
}

impl<'a> Object<'a> {
    fn require_context(&self, handle: &Handle<'_>) -> Result<(), Failure> {
        if !ptr::eq(self.handle, handle) {
            return Err(Failure::new("PDF オブジェクトの所属先が一致しません。"));
        }
        Ok(())
    }

    pub(crate) fn kind(&self) -> Result<Kind, Failure> {
        // SAFETY: This object and context belong together and are live.
        let code = self
            .handle
            .call(|raw| unsafe { ffi::qpdf_oh_get_type_code(raw, self.id) })?;
        Ok(match code {
            ffi::qpdf_object_type_e_ot_null => Kind::Null,
            ffi::qpdf_object_type_e_ot_array => Kind::Array,
            ffi::qpdf_object_type_e_ot_dictionary => Kind::Dictionary,
            ffi::qpdf_object_type_e_ot_stream => Kind::Stream,
            _ => Kind::Other,
        })
    }

    pub(crate) fn key(&self, name: &CStr) -> Result<Object<'a>, Failure> {
        // SAFETY: The object belongs to this context and qpdf copies the key if needed.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_oh_get_key_if_dict(raw, self.id, name.as_ptr()) })
    }

    pub(crate) fn has_key(&self, name: &CStr) -> Result<bool, Failure> {
        // SAFETY: The object belongs to this context and the key is NUL-terminated.
        self.handle
            .call(|raw| unsafe { ffi::qpdf_oh_has_key(raw, self.id, name.as_ptr()) != 0 })
    }

    pub(crate) fn replace(&self, name: &CStr, value: &Object<'_>) -> Result<(), Failure> {
        value.require_context(self.handle)?;
        // SAFETY: Both object handles belong to raw and the key is NUL-terminated.
        self.handle
            .call(|raw| unsafe { ffi::qpdf_oh_replace_key(raw, self.id, name.as_ptr(), value.id) })
    }

    pub(crate) fn array_len(&self) -> Result<c_int, Failure> {
        // SAFETY: The object belongs to this context.
        self.handle
            .call(|raw| unsafe { ffi::qpdf_oh_get_array_n_items(raw, self.id) })
    }

    pub(crate) fn item(&self, index: c_int) -> Result<Object<'a>, Failure> {
        // SAFETY: The handle belongs to this context. qpdf checks the array bounds.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_oh_get_array_item(raw, self.id, index) })
    }

    pub(crate) fn append(&self, item: &Object<'_>) -> Result<(), Failure> {
        item.require_context(self.handle)?;
        // SAFETY: Both object handles belong to raw.
        self.handle
            .call(|raw| unsafe { ffi::qpdf_oh_append_item(raw, self.id, item.id) })
    }

    pub(crate) fn integer(&self) -> Result<Option<i64>, Failure> {
        let mut value = 0;
        // SAFETY: The output points to a writable integer and the handle belongs to raw.
        self.handle.call(|raw| unsafe {
            (ffi::qpdf_oh_get_value_as_longlong(raw, self.id, &mut value) != 0).then_some(value)
        })
    }

    pub(crate) fn number(&self) -> Result<Option<f64>, Failure> {
        let mut value = 0.0;
        // SAFETY: The output points to a writable double and the handle belongs to raw.
        self.handle.call(|raw| unsafe {
            (ffi::qpdf_oh_get_value_as_number(raw, self.id, &mut value) != 0).then_some(value)
        })
    }

    pub(crate) fn is_name(&self, name: &CStr) -> Result<bool, Failure> {
        // SAFETY: The object belongs to this context and the name is NUL-terminated.
        self.handle.call(|raw| unsafe {
            ffi::qpdf_oh_is_name_and_equals(raw, self.id, name.as_ptr()) != 0
        })
    }

    pub(crate) fn indirect_id(&self) -> Result<Option<(c_int, c_int)>, Failure> {
        // SAFETY: The object belongs to this context. qpdf returns object ID 0 for direct objects.
        let id = self
            .handle
            .call(|raw| unsafe { ffi::qpdf_oh_get_object_id(raw, self.id) })?;
        if id == 0 {
            return Ok(None);
        }
        let generation = self
            .handle
            .call(|raw| unsafe { ffi::qpdf_oh_get_generation(raw, self.id) })?;
        Ok(Some((id, generation)))
    }

    pub(crate) fn make_indirect(&self) -> Result<Object<'a>, Failure> {
        // SAFETY: The source and resulting handle belong to the same context.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_make_indirect_object(raw, self.id) })
    }

    pub(crate) fn stream_dictionary(&self) -> Result<Object<'a>, Failure> {
        // SAFETY: The object belongs to this context.
        self.handle
            .object(|raw| unsafe { ffi::qpdf_oh_get_dict(raw, self.id) })
    }

    pub(crate) fn page_contents(&self) -> Result<Vec<u8>, Failure> {
        let mut buffer = MallocBuffer(ptr::null_mut());
        let mut len = 0;
        // SAFETY: qpdf writes to the two output pointers. The wrapper frees the returned buffer.
        self.handle.status(|raw| unsafe {
            ffi::qpdf_oh_get_page_content_data(raw, self.id, &mut buffer.0, &mut len)
        })?;
        // SAFETY: The returned memory, when nonempty, holds len initialized bytes.
        unsafe { copy_buffer(buffer.0, len) }
    }
}

struct MallocBuffer(*mut u8);

impl Drop for MallocBuffer {
    fn drop(&mut self) {
        // SAFETY: qpdf_oh_free_buffer accepts a pointer to a null or qpdf-allocated buffer.
        unsafe { ffi::qpdf_oh_free_buffer(&mut self.0) };
    }
}

// SAFETY: With len > 0, a non-null pointer must refer to len initialized bytes in one allocation.
unsafe fn copy_buffer(buffer: *const u8, len: usize) -> Result<Vec<u8>, Failure> {
    if len == 0 {
        return Ok(Vec::new());
    }
    if buffer.is_null() {
        return Err(Failure::new("qpdf のバッファが不正です。"));
    }
    let mut bytes = large_buffer::allocate(len as u64)?;
    // SAFETY: The caller guarantees the initialized buffer, and reserving len bytes has
    // already checked that its length fits within isize.
    bytes.extend_from_slice(unsafe { slice::from_raw_parts(buffer, len) });
    Ok(bytes)
}

// SAFETY: The caller must pass a live qpdf context and a diagnostic from that context.
unsafe fn diagnostic(raw: ffi::qpdf_data, error: ffi::qpdf_error) -> String {
    let text = unsafe { ffi::qpdf_get_error_full_text(raw, error) };
    if text.is_null() {
        return "qpdf の診断を取得できませんでした。".into();
    }
    // SAFETY: qpdf returns a NUL-terminated diagnostic valid until the next qpdf call.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}
