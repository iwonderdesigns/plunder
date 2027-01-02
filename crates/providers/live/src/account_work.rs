//! A settings writer announces its intent before waiting for an active
//! provider operation. Kernel locks disappear even if either helper is killed.
use super::*;
use std::fs::{File, TryLockError};

pub(super) struct Work {
    _active: Option<File>,
}

impl Profile {
    pub(super) fn work_file(&self, generation: &str, role: &str) -> Result<File> {
        if generation.len() != 32 || !generation.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(Error::Storage);
        }
        File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(Path::new(&self.namespace).join(format!("{role}-{generation}.lock")))
            .map_err(storage)
    }

    pub(super) fn change_pending(&self, a: &str) -> Result<bool> {
        if self.namespace.is_empty() {
            return Ok(false);
        }
        let file = self.work_file(&self.generation(a)?, "change")?;
        match file.try_lock_shared() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(_) => Err(Error::Storage),
        }
    }

    pub(super) fn account_work(&self, a: &str) -> Result<Option<Work>> {
        if self.namespace.is_empty() {
            return Ok(Some(Work { _active: None }));
        }
        let generation = self.generation(a)?;
        let active = self.work_file(&generation, "active")?;
        match active.try_lock_shared() {
            Ok(()) => (),
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(_) => return Err(Error::Storage),
        }
        if self.generation(a)? != generation || self.change_pending(a)? {
            return Ok(None);
        }
        Ok(Some(Work {
            _active: Some(active),
        }))
    }

    pub(super) fn change_account(&self, a: &str) -> Result<Option<(File, File)>> {
        if self.namespace.is_empty() {
            return Ok(None);
        }
        let generation = self.generation(a)?;
        let intent = self.work_file(&generation, "change")?;
        intent.try_lock().map_err(storage)?;
        let active = self.work_file(&generation, "active")?;
        active.lock().map_err(storage)?;
        Ok(Some((active, intent)))
    }
}
