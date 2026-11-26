use std::ffi::{CStr, c_int};
use std::marker::PhantomData;
use std::ptr;
use std::slice;

use qpdf_sys::*;

struct Document<'a> {
    raw: qpdf_data,
    bytes: PhantomData<&'a [u8]>,
}

impl Drop for Document<'_> {
    fn drop(&mut self) {
        unsafe { qpdf_cleanup(&mut self.raw) };
    }
}

impl<'a> Document<'a> {
    fn read(bytes: &'a [u8]) -> (Self, c_int) {
        unsafe {
            let raw = qpdf_init();
            assert!(!raw.is_null());
            let document = Self {
                raw,
                bytes: PhantomData,
            };
            qpdf_silence_errors(raw);
            qpdf_set_suppress_warnings(raw, 1);
            let status = qpdf_read_memory(
                raw,
                c"spike".as_ptr(),
                bytes.as_ptr().cast(),
                bytes.len() as _,
                c"".as_ptr(),
            );
            (document, status)
        }
    }

    fn error(&self) -> Option<(qpdf_error_code_e, String)> {
        unsafe {
            let error = qpdf_get_error(self.raw);
            if error.is_null() {
                return None;
            }
            let code = qpdf_get_error_code(self.raw, error);
            let message = CStr::from_ptr(qpdf_get_error_full_text(self.raw, error));
            Some((code, message.to_string_lossy().into_owned()))
        }
    }

    fn check(&self, status: c_int) {
        assert_eq!(status as u32 & QPDF_ERRORS, 0, "{:?}", self.error());
        assert_eq!(self.error(), None);
    }

    fn read_ok(bytes: &'a [u8]) -> Self {
        let (document, status) = Self::read(bytes);
        document.check(status);
        document
    }

    fn write(&self, allow_copy: Option<bool>) -> Vec<u8> {
        let raw = self.raw;
        unsafe {
            self.check(qpdf_init_write_memory(raw));
            qpdf_set_compress_streams(raw, 1);
            if let Some(allow_copy) = allow_copy {
                qpdf_set_r6_encryption_parameters2(
                    raw,
                    c"".as_ptr(),
                    c"spike-owner".as_ptr(),
                    1,
                    c_int::from(allow_copy),
                    0,
                    0,
                    0,
                    0,
                    qpdf_r3_print_e_qpdf_r3p_full,
                    1,
                );
            }
            self.check(qpdf_write(raw));
            let bytes = qpdf_get_buffer(raw);
            assert!(!bytes.is_null());
            slice::from_raw_parts(bytes, qpdf_get_buffer_length(raw)).to_vec()
        }
    }

    fn stream(&self, bytes: &[u8]) -> qpdf_oh {
        unsafe {
            let stream = qpdf_oh_new_stream(self.raw);
            let null = qpdf_oh_new_null(self.raw);
            qpdf_oh_replace_stream_data(self.raw, stream, bytes.as_ptr(), bytes.len(), null, null);
            stream
        }
    }
}

pub fn encrypt(input: &[u8], allow_copy: bool) -> Vec<u8> {
    let bytes = Document::read_ok(input).write(Some(allow_copy));
    let document = Document::read_ok(&bytes);
    let raw = document.raw;
    unsafe {
        let trailer = qpdf_get_trailer(raw);
        let encrypt = qpdf_oh_get_key(raw, trailer, c"/Encrypt".as_ptr());
        assert_ne!(qpdf_oh_is_dictionary(raw, encrypt), 0);
        let revision = qpdf_oh_get_key(raw, encrypt, c"/R".as_ptr());
        let version = qpdf_oh_get_key(raw, encrypt, c"/V".as_ptr());
        let permissions = qpdf_oh_get_key(raw, encrypt, c"/P".as_ptr());
        let filter = qpdf_oh_get_key(raw, encrypt, c"/Filter".as_ptr());
        let crypt_filters = qpdf_oh_get_key(raw, encrypt, c"/CF".as_ptr());
        let standard = qpdf_oh_get_key(raw, crypt_filters, c"/StdCF".as_ptr());
        let method = qpdf_oh_get_key(raw, standard, c"/CFM".as_ptr());
        assert_eq!(qpdf_oh_get_int_value(raw, revision), 6);
        assert_eq!(qpdf_oh_get_int_value(raw, version), 5);
        assert_eq!(CStr::from_ptr(qpdf_oh_get_name(raw, filter)), c"/Standard");
        assert_eq!(CStr::from_ptr(qpdf_oh_get_name(raw, method)), c"/AESV3");
        assert_ne!(qpdf_is_encrypted(raw), 0);
        assert_ne!(qpdf_allow_print_high_res(raw), 0);
        assert_eq!(qpdf_allow_extract_all(raw) != 0, allow_copy);
        assert_eq!(qpdf_allow_modify_assembly(raw), 0);
        assert_eq!(qpdf_allow_modify_annotation(raw), 0);
        assert_eq!(qpdf_allow_modify_form(raw), 0);
        assert_eq!(qpdf_allow_modify_other(raw), 0);
        println!(
            "qpdf {} wrote PDF {} extension {}, /R 6 /V 5 /P {}, copy={allow_copy}",
            CStr::from_ptr(qpdf_get_qpdf_version()).to_string_lossy(),
            CStr::from_ptr(qpdf_get_pdf_version(raw)).to_string_lossy(),
            qpdf_get_pdf_extension_level(raw),
            qpdf_oh_get_int_value(raw, permissions),
        );
    }
    drop(document);
    bytes
}

pub fn check_certificate(bytes: &[u8]) {
    let (document, status) = Document::read(bytes);
    let error = document.error();
    let encrypted = unsafe { qpdf_is_encrypted(document.raw) };
    println!("read status={status}, encrypted={encrypted}, error={error:?}");
    assert_ne!(status as u32 & QPDF_ERRORS, 0);
    assert_eq!(
        error.map(|(code, _)| code),
        Some(qpdf_error_code_e_qpdf_e_unsupported)
    );
    assert_ne!(encrypted, 0);
    let (plain, status) = Document::read(b"not a PDF");
    assert_ne!(status as u32 & QPDF_ERRORS, 0);
    assert!(plain.error().is_some());
    assert_eq!(unsafe { qpdf_is_encrypted(plain.raw) }, 0);
}

pub fn overlay(input: &[u8], watermark: &[u8]) -> Vec<u8> {
    let source = Document::read_ok(watermark);
    let output = Document::read_ok(input);
    let src = source.raw;
    let dst = output.raw;
    unsafe {
        source.check(qpdf_push_inherited_attributes_to_page(src));
        output.check(qpdf_push_inherited_attributes_to_page(dst));
        let page = qpdf_get_page_n(src, 0);
        let resources = qpdf_oh_get_key(src, page, c"/Resources".as_ptr());
        let resources = if qpdf_oh_is_indirect(src, resources) == 0 {
            qpdf_make_indirect_object(src, resources)
        } else {
            resources
        };
        let copied = qpdf_oh_copy_foreign_object(dst, src, resources);

        let mut buffer = ptr::null_mut();
        let mut length = 0;
        source.check(qpdf_oh_get_page_content_data(
            src,
            page,
            &mut buffer,
            &mut length,
        ));
        assert!(!buffer.is_null());
        let form = output.stream(slice::from_raw_parts(buffer, length));
        qpdf_oh_free_buffer(&mut buffer);
        let dictionary = qpdf_oh_get_dict(dst, form);
        for (key, value) in [
            (c"/Type", qpdf_oh_new_name(dst, c"/XObject".as_ptr())),
            (c"/Subtype", qpdf_oh_new_name(dst, c"/Form".as_ptr())),
            (c"/BBox", qpdf_oh_parse(dst, c"[0 0 360 240]".as_ptr())),
            (c"/Resources", copied),
        ] {
            qpdf_oh_replace_key(dst, dictionary, key.as_ptr(), value);
        }

        let before = output.stream(b"q\n");
        let after = output.stream(b"\nQ\nq\n/Artifact <</Type /Pagination /Subtype /Watermark>> BDC\n/PdfStampWm0 Do\nEMC\nQ\n");
        for index in 0..qpdf_get_num_pages(dst) as usize {
            let page = qpdf_get_page_n(dst, index);
            let resources = qpdf_oh_get_key(dst, page, c"/Resources".as_ptr());
            let mut xobjects = qpdf_oh_get_key(dst, resources, c"/XObject".as_ptr());
            if qpdf_oh_is_null(dst, xobjects) != 0 {
                xobjects = qpdf_oh_new_dictionary(dst);
                qpdf_oh_replace_key(dst, resources, c"/XObject".as_ptr(), xobjects);
            }
            assert_ne!(qpdf_oh_is_dictionary(dst, xobjects), 0);
            qpdf_oh_replace_key(dst, xobjects, c"/PdfStampWm0".as_ptr(), form);
            let original = qpdf_oh_get_key(dst, page, c"/Contents".as_ptr());
            assert_ne!(qpdf_oh_is_stream(dst, original), 0);
            let contents = qpdf_oh_new_array(dst);
            for stream in [before, original, after] {
                qpdf_oh_append_item(dst, contents, stream);
            }
            qpdf_oh_replace_key(dst, page, c"/Contents".as_ptr(), contents);
        }
        output.check(0);
    }
    output.write(None)
}
