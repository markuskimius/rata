//! Owner-only files and folders, for secrets and private keys: checking
//! that others can't read them, and making a folder owner-only.
//!
//! On Unix that is the mode bits (700 and 600). On Windows it is the access
//! list: others may read a file if it allows reading to anyone but its
//! owner, the current user, SYSTEM, or the Administrators group (who can read every file
//! anyway); making a folder owner-only gives it a protected access list that
//! allows only the current user, which files created in it inherit.

use std::io;
use std::path::Path;

/// Whether someone other than the owner (and, on Windows, SYSTEM and
/// Administrators) may read `path`. False when it can't be told.
pub fn others_can_read(path: &Path) -> bool {
    imp::others_can_read(path)
}

/// Make a folder owner-only: on Unix mode 700, on Windows an access list
/// that allows only the current user, inherited by what is created in it.
pub fn restrict_dir(path: &Path) -> io::Result<()> {
    imp::restrict_dir(path)
}

/// The command that makes `rel` (a folder if `dir`) owner-only, for
/// messages.
pub fn fix_hint(rel: &str, dir: bool) -> String {
    if cfg!(windows) {
        let rel = rel.replace('/', "\\");
        let grant = if dir { "(OI)(CI)F" } else { "F" };
        format!("icacls {rel} /inheritance:r /grant:r \"%USERNAME%:{grant}\"")
    } else if dir {
        format!("chmod 700 {rel}")
    } else {
        format!("chmod 600 {rel}")
    }
}

#[cfg(unix)]
mod imp {
    use std::fs;
    use std::io;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    pub fn others_can_read(path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o077 != 0)
    }

    pub fn restrict_dir(path: &Path) -> io::Result<()> {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
    }
}

#[cfg(windows)]
mod imp {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_SUCCESS, GENERIC_ALL, GENERIC_READ, HANDLE, LocalFree,
    };
    use windows_sys::Win32::Security::Authorization::{
        EXPLICIT_ACCESS_W, GetNamedSecurityInfoW, NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, SET_ACCESS,
        SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetTokenInformation,
        INHERIT_ONLY_ACE, IsWellKnownSid, OWNER_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
        SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY, TOKEN_USER, TokenUser,
        WinBuiltinAdministratorsSid, WinCreatorOwnerSid, WinLocalSystemSid,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// ACCESS_ALLOWED_ACE_TYPE (in Win32_System_SystemServices).
    const ACCESS_ALLOWED: u8 = 0;
    /// FILE_READ_DATA (in Win32_Storage_FileSystem).
    const FILE_READ_DATA: u32 = 1;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    pub fn others_can_read(path: &Path) -> bool {
        let name = wide(path);
        let mut owner: PSID = ptr::null_mut();
        let mut dacl: *mut ACL = ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        // SAFETY: the out-pointers are valid; sd is freed below.
        let rc = unsafe {
            GetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut sd,
            )
        };
        if rc != ERROR_SUCCESS {
            return false;
        }
        // The current user counts as the owner: files an administrator
        // creates are owned by the Administrators group.
        let me = current_user().ok();
        // SAFETY: me holds a TOKEN_USER written by GetTokenInformation.
        let me_sid = me
            .as_ref()
            .map(|b| unsafe { (*b.as_ptr().cast::<TOKEN_USER>()).User.Sid });
        // A null access list allows everyone everything.
        let mut open = dacl.is_null();
        if !open {
            // SAFETY: dacl points into sd, which is alive until LocalFree.
            let count = unsafe { (*dacl).AceCount };
            for i in 0..u32::from(count) {
                let mut ace: *mut core::ffi::c_void = ptr::null_mut();
                // SAFETY: i is below the ACE count.
                if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
                    continue;
                }
                let ace = ace as *const ACCESS_ALLOWED_ACE;
                // SAFETY: every ACE starts with an ACE_HEADER; the mask and
                // SID are read only for ACCESS_ALLOWED_ACE.
                let (kind, flags, mask) = unsafe {
                    (
                        (*ace).Header.AceType,
                        u32::from((*ace).Header.AceFlags),
                        (*ace).Mask,
                    )
                };
                if kind != ACCESS_ALLOWED || flags & INHERIT_ONLY_ACE != 0 {
                    continue;
                }
                if mask & (FILE_READ_DATA | GENERIC_READ | GENERIC_ALL) == 0 {
                    continue;
                }
                // SAFETY: SidStart is the first word of the ACE's SID.
                let sid = unsafe { ptr::addr_of!((*ace).SidStart) } as PSID;
                // SAFETY: both are valid SIDs.
                let trusted = unsafe {
                    (!owner.is_null() && EqualSid(sid, owner) != 0)
                        || me_sid.is_some_and(|m| EqualSid(sid, m) != 0)
                        || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                        || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
                        || IsWellKnownSid(sid, WinCreatorOwnerSid) != 0
                };
                if !trusted {
                    open = true;
                    break;
                }
            }
        }
        // SAFETY: sd was allocated by GetNamedSecurityInfoW.
        unsafe { LocalFree(sd) };
        open
    }

    /// The current user's SID, in a buffer that must outlive its use.
    fn current_user() -> io::Result<Vec<u64>> {
        let mut token: HANDLE = ptr::null_mut();
        // SAFETY: token is an out-pointer, closed below.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut len = 0u32;
        // SAFETY: a size query with no buffer.
        unsafe { GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut len) };
        // u64s keep TOKEN_USER aligned.
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        // SAFETY: buf holds len bytes.
        let ok = unsafe {
            GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len)
        };
        let err = io::Error::last_os_error();
        // SAFETY: token came from OpenProcessToken.
        unsafe { CloseHandle(token) };
        if ok == 0 {
            return Err(err);
        }
        Ok(buf)
    }

    pub fn restrict_dir(path: &Path) -> io::Result<()> {
        let user = current_user()?;
        // SAFETY: user holds a TOKEN_USER written by GetTokenInformation.
        let sid = unsafe { (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        let entry = EXPLICIT_ACCESS_W {
            grfAccessPermissions: GENERIC_ALL,
            grfAccessMode: SET_ACCESS,
            grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
            Trustee: TRUSTEE_W {
                pMultipleTrustee: ptr::null_mut(),
                MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
                TrusteeForm: TRUSTEE_IS_SID,
                TrusteeType: TRUSTEE_IS_USER,
                ptstrName: sid.cast(),
            },
        };
        let mut acl: *mut ACL = ptr::null_mut();
        // SAFETY: one entry; acl is freed below.
        let rc = unsafe { SetEntriesInAclW(1, &entry, ptr::null(), &mut acl) };
        if rc != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        let name = wide(path);
        // SAFETY: name is NUL-terminated; acl is valid.
        let rc = unsafe {
            SetNamedSecurityInfoW(
                name.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                acl,
                ptr::null(),
            )
        };
        // SAFETY: acl was allocated by SetEntriesInAclW.
        unsafe { LocalFree(acl.cast()) };
        if rc != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        Ok(())
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    use std::io;
    use std::path::Path;

    pub fn others_can_read(_path: &Path) -> bool {
        false
    }

    pub fn restrict_dir(_path: &Path) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restricted_folder_and_its_files_are_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("private");
        std::fs::create_dir(&private).unwrap();
        restrict_dir(&private).unwrap();
        assert!(!others_can_read(&private));
        // As rata writes secrets and keys: mode 600 on Unix; inherited from
        // the folder on Windows.
        let f = private.join("a.secret");
        crate::rmp::pki::write_private(&f, b"x").unwrap();
        assert!(!others_can_read(&f));
    }

    #[cfg(unix)]
    #[test]
    fn a_readable_file_is_found() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.secret");
        std::fs::write(&f, "x").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(others_can_read(&f));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_everyone_can_read_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.secret");
        std::fs::write(&f, "x").unwrap();
        // *S-1-1-0 is Everyone.
        let ok = std::process::Command::new("icacls")
            .arg(&f)
            .args(["/grant", "*S-1-1-0:R"])
            .status()
            .unwrap();
        assert!(ok.success());
        assert!(others_can_read(&f));
    }
}
