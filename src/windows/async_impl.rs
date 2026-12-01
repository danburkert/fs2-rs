macro_rules! allocate_size {
  ($file: ty) => {
    fn standard_info(file: &$file) -> Result<FILE_STANDARD_INFO> {
      unsafe {
        let mut info: FILE_STANDARD_INFO = mem::zeroed();

        let ret = GetFileInformationByHandleEx(
          file.as_raw_handle() as HANDLE,
          FileStandardInfo,
          &mut info as *mut _ as *mut _,
          mem::size_of::<FILE_STANDARD_INFO>() as u32,
        );

        if ret == 0 {
          Err(Error::last_os_error())
        } else {
          Ok(info)
        }
      }
    }

    pub async fn allocated_size(file: &$file) -> Result<u64> {
      standard_info(file).map(|info| info.AllocationSize as u64)
    }
  };
}

macro_rules! allocate {
  ($file: ty) => {
    pub async fn allocate(file: &$file, len: u64) -> Result<()> {
      // Both sizes come from a single query. `metadata()` was observed to
      // report a stale, smaller size, which led to an unnecessary `set_len`
      // call (#13).
      let info = standard_info(file)?;
      if (info.AllocationSize as u64) < len {
        unsafe {
          let mut allocation_info: FILE_ALLOCATION_INFO = mem::zeroed();
          allocation_info.AllocationSize = len as i64;
          let ret = SetFileInformationByHandle(
            file.as_raw_handle() as HANDLE,
            FileAllocationInfo,
            &mut allocation_info as *mut _ as *mut _,
            mem::size_of::<FILE_ALLOCATION_INFO>() as u32,
          );
          if ret == 0 {
            return Err(Error::last_os_error());
          }
        }
      }
      // Allocation may already cover `len` while the file is shorter, e.g.
      // after truncation, so the size is checked separately.
      if (info.EndOfFile as u64) < len {
        file.set_len(len).await
      } else {
        Ok(())
      }
    }
  };
}

macro_rules! test_mod {
    ($annotation:meta, $($use_stmt:item)*) => {
        #[cfg(test)]
        mod test {
          extern crate tempfile;

          use crate::TryLockError;

          $(
              $use_stmt
          )*

          /// A file handle may not be exclusively locked multiple times, or exclusively locked and then
          /// shared locked.
          #[$annotation]
          async fn lock_non_reentrant() {
              let tempdir = tempfile::TempDir::with_prefix("fs4").unwrap();
              let path = tempdir.path().join("fs4");
              let file = fs::OpenOptions::new()
                  .read(true)
                  .write(true)
                  .create(true)
                  .open(&path)
                  .await
                  .unwrap();

              // Multiple exclusive locks fails.
              file.lock().unwrap();
              assert!(matches!(file.try_lock(), Err(TryLockError::WouldBlock)));
              file.unlock().unwrap();

              // Shared then Exclusive locks fails.
              file.lock_shared().unwrap();
              assert!(matches!(file.try_lock(), Err(TryLockError::WouldBlock)));
          }

          /// A file handle can hold an exclusive lock and any number of shared locks, all of which must
          /// be unlocked independently.
          #[$annotation]
          async fn lock_layering() {
              let tempdir = tempfile::TempDir::with_prefix("fs4").unwrap();
              let path = tempdir.path().join("fs4");
              let file = fs::OpenOptions::new()
                  .read(true)
                  .write(true)
                  .create(true)
                  .open(&path)
                  .await
                  .unwrap();

              // Open two shared locks on the file, and then try and fail to open an exclusive lock.
              file.lock().unwrap();
              file.lock_shared().unwrap();
              file.lock_shared().unwrap();
              assert!(
                  matches!(file.try_lock(), Err(TryLockError::WouldBlock)),
                  "the first try lock exclusive",
              );

              // Pop one of the shared locks and try again.
              file.unlock().unwrap();
              assert!(
                  matches!(file.try_lock(), Err(TryLockError::WouldBlock)),
                  "pop the first shared lock",
              );

              // Pop the second shared lock and try again.
              file.unlock().unwrap();
              assert!(
                  matches!(file.try_lock(), Err(TryLockError::WouldBlock)),
                  "pop the second shared lock",
              );

              // Pop the exclusive lock and finally succeed.
              file.unlock().unwrap();
              file.lock().unwrap();
          }

          /// A file handle with multiple open locks will have all locks closed on drop.
          #[$annotation]
          async fn lock_layering_cleanup() {
              let tempdir = tempfile::TempDir::with_prefix("fs4").unwrap();
              let path = tempdir.path().join("fs4");
              let file1 = fs::OpenOptions::new()
                  .read(true)
                  .write(true)
                  .create(true)
                  .open(&path)
                  .await
                  .unwrap();
              let file2 = fs::OpenOptions::new()
                  .read(true)
                  .write(true)
                  .create(true)
                  .open(&path)
                  .await
                  .unwrap();

              // Open two shared locks on the file, and then try and fail to open an exclusive lock.
              file1.lock_shared().unwrap();
              assert!(matches!(file2.try_lock(), Err(TryLockError::WouldBlock)));

              drop(file1);
              file2.lock().unwrap();
          }
        }
    };
}

cfg_async_std! {
    pub(crate) mod async_std_impl;
}

cfg_fs_err2_tokio! {
    pub(crate) mod fs_err2_tokio_impl;
}

cfg_fs_err3_tokio! {
    pub(crate) mod fs_err3_tokio_impl;
}

cfg_smol! {
    pub(crate) mod smol_impl;
}

cfg_tokio! {
    pub(crate) mod tokio_impl;
}
