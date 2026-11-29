use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::Path;

#[cfg(target_vendor = "apple")]
mod compression;

pub mod publication;
pub mod metadata;

pub fn sync_ordered(file: &File) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    {
        use std::os::fd::AsRawFd;
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_BARRIERFSYNC) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle};
        use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, ReOpenFile,
        };
        match file.sync_all() {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                let handle = unsafe {
                    ReOpenFile(file.as_raw_handle(), GENERIC_WRITE,
                        FILE_SHARE_DELETE | FILE_SHARE_READ | FILE_SHARE_WRITE, 0)
                };
                if handle == INVALID_HANDLE_VALUE { return Err(io::Error::last_os_error()); }
                unsafe { File::from_raw_handle(handle) }.sync_all()
            }
            result => result,
        }
    }
    #[cfg(not(any(target_vendor = "apple", windows)))]
    {
        file.sync_all()
    }
}

pub fn sync_directory_ordered(path: &Path) -> io::Result<()> {
    #[cfg(not(windows))]
    { sync_ordered(&File::open(path)?) }
    #[cfg(windows)]
    {
        let metadata = std::fs::symlink_metadata(path)?;
        if metadata.is_dir() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::NotADirectory, "directory sync target is not a directory"))
        }
    }
}

pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<File> {
    #[cfg(target_vendor = "apple")]
    let prepared = compression::FileCompression::open(
        path.parent()
            .ok_or_else(|| io::Error::other("new file has no parent"))?,
    )?
    .map(|compression| compression.prepare(path, bytes))
    .transpose()?
    .flatten();
    #[cfg(not(target_vendor = "apple"))]
    let prepared: Option<File> = None;
    let mut file = match prepared {
        Some(file) => file,
        None => {
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(path)?;
            if let Err(error) = file.write_all(bytes) {
                drop(file);
                let _ = std::fs::remove_file(path);
                return Err(error);
            }
            file
        }
    };
    let verified = (|| {
        file.rewind()?;
        let mut buffer = [0u8; 65536];
        for chunk in bytes.chunks(buffer.len()) {
            file.read_exact(&mut buffer[..chunk.len()])?;
            if buffer[..chunk.len()] != *chunk {
                return Err(io::Error::other("new file failed exact byte verification"));
            }
        }
        if file.read(&mut buffer[..1])? != 0 {
            return Err(io::Error::other("new file contains additional bytes"));
        }
        Ok(())
    })();
    if let Err(error) = verified {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(file)
}
