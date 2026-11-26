use std::ffi::{CStr, CString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn c_path(path: &Path) -> CString {
    CString::new(path.as_os_str().as_bytes()).unwrap()
}

fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    let from = c_path(from);
    let to = c_path(to);
    let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub fn check(directory: &Path) -> io::Result<()> {
    if fs::read_dir(directory)?.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "use an empty test directory",
        ));
    }
    let dir = fs::File::open(directory)?;
    let mut stats = MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::fstatfs(dir.as_raw_fd(), stats.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let stats = unsafe { stats.assume_init() };
    let fs_name = unsafe { CStr::from_ptr(stats.f_fstypename.as_ptr()) }.to_string_lossy();
    println!(
        "{fs_name}, MNT_LOCAL={}",
        stats.f_flags & libc::MNT_LOCAL as u32 != 0
    );

    let source = directory.join("source");
    let target = directory.join("target-file");
    let link = directory.join("hard-link");
    let fifo = directory.join("fifo");
    unsafe { libc::umask(0o027) };
    let new_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&source)?;
    println!(
        "create_new mode={:04o}",
        new_file.metadata()?.permissions().mode() & 0o777
    );
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)?
        .write_all(b"existing")?;
    let collision = rename_excl(&source, &target).map_err(|error| error.raw_os_error());
    let untouched = fs::read(&target)? == b"existing";
    println!("rename existing: {collision:?}, contents preserved={untouched}");
    assert!(collision.is_err() && untouched && source.exists());
    fs::remove_file(&target)?;

    let linked = fs::hard_link(&source, &link).map_err(|error| error.raw_os_error());
    println!("link: {linked:?}");
    if linked.is_ok() {
        fs::remove_file(&link)?;
    }
    let renamed = rename_excl(&source, &target).map_err(|error| error.raw_os_error());
    println!("rename new: {renamed:?}");
    let fifo_path = c_path(&fifo);
    if unsafe { libc::mkfifo(fifo_path.as_ptr(), 0o600) } == 0 {
        let fd = unsafe { libc::open(fifo_path.as_ptr(), libc::O_RDONLY | libc::O_NONBLOCK) };
        assert!(fd >= 0, "{}", io::Error::last_os_error());
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut stats = MaybeUninit::<libc::stat>::uninit();
        assert_eq!(
            unsafe { libc::fstat(fd.as_raw_fd(), stats.as_mut_ptr()) },
            0
        );
        assert_eq!(
            unsafe { stats.assume_init() }.st_mode & libc::S_IFMT,
            libc::S_IFIFO
        );
        println!("FIFO: open without a writer returned and fstat identified FIFO");
        fs::remove_file(&fifo)?;
    } else {
        println!("mkfifo: {}", io::Error::last_os_error());
    }
    if renamed.is_err() {
        fs::remove_file(source)?;
    }
    Ok(())
}
