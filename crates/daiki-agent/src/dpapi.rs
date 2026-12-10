//! Windows DPAPI token compatibility. No plaintext token files or console output.
#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, fs, path::{Path,PathBuf}, ptr, sync::atomic::{compiler_fence,Ordering}};
    use std::os::windows::fs::MetadataExt;

    const CRYPTPROTECT_UI_FORBIDDEN:u32=1;
    const MAX_PROTECTED_TOKEN_BYTES:u64=4096;
    #[repr(C)]
    struct DataBlob { cb_data:u32, pb_data:*mut u8 }
    #[link(name="Crypt32")]
    unsafe extern "system" {
        fn CryptUnprotectData(input:*mut DataBlob,description:*mut *mut u16,
            entropy:*mut DataBlob,reserved:*mut c_void,prompt:*mut c_void,
            flags:u32,output:*mut DataBlob)->i32;
        #[cfg(test)]
        fn CryptProtectData(input:*mut DataBlob,description:*const u16,
            entropy:*mut DataBlob,reserved:*mut c_void,prompt:*mut c_void,
            flags:u32,output:*mut DataBlob)->i32;
    }
    #[link(name="Kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory:*mut c_void)->*mut c_void;
    }
    pub fn decrypt(ciphertext:&[u8])->Result<String,&'static str>{
        if ciphertext.len()<16 || ciphertext.len()>MAX_PROTECTED_TOKEN_BYTES as usize {
            return Err("dpapi_ciphertext_size_invalid");
        }
        let mut input=DataBlob{cb_data:ciphertext.len() as u32,pb_data:ciphertext.as_ptr() as *mut u8};
        let mut output=DataBlob{cb_data:0,pb_data:ptr::null_mut()};
        let ok=unsafe {
            CryptUnprotectData(&mut input,ptr::null_mut(),ptr::null_mut(),
                ptr::null_mut(),ptr::null_mut(),CRYPTPROTECT_UI_FORBIDDEN,&mut output)
        };
        if ok==0 || output.pb_data.is_null(){return Err("dpapi_decrypt_failed");}
        let bytes=unsafe{std::slice::from_raw_parts_mut(output.pb_data,output.cb_data as usize)};
        let result=String::from_utf8(bytes.to_vec()).map_err(|_|"dpapi_plaintext_not_utf8");
        for byte in bytes.iter_mut() { unsafe{ptr::write_volatile(byte,0);} }
        compiler_fence(Ordering::SeqCst);
        unsafe{LocalFree(output.pb_data as *mut c_void);}
        result
    }
    fn read_protected(path:&Path)->Result<String,&'static str>{
        let meta=fs::symlink_metadata(path).map_err(|_|"dpapi_file_missing")?;
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 ||
            meta.len()<16 || meta.len()>MAX_PROTECTED_TOKEN_BYTES {
            return Err("dpapi_file_invalid");
        }
        let blob=fs::read(path).map_err(|_|"dpapi_file_unreadable")?;
        decrypt(&blob)
    }
    pub fn read_token()->Result<String,&'static str>{
        let machine=Path::new(r"C:\ProgramData\DaikiRemoteMCP\agent-token-machine.bin");
        if machine.exists(){return read_protected(machine);}
        let base=std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
            .ok_or("local_app_data_missing")?;
        read_protected(&base.join("DaikiRemoteMCP").join("agent-token.bin"))
    }
    /// Consent is local, opt-in, machine bound and never logged or auto-created.
    pub fn has_screen_consent(device_id:&str)->bool{
        if device_id.is_empty() || device_id.len()>128{return false;}
        let path=Path::new(r"C:\ProgramData\DaikiRemoteMCP\screen-consent.dat");
        fs::read(path).ok().and_then(|bytes|decrypt(&bytes).ok())
            .is_some_and(|s|s==format!("screen-consent-v1:{device_id}")||s==device_id)
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        fn encrypt_for_test(data:&[u8])->Vec<u8> {
            let mut input=DataBlob{cb_data:data.len() as u32,pb_data:data.as_ptr() as *mut u8};
            let mut output=DataBlob{cb_data:0,pb_data:ptr::null_mut()};
            let ok=unsafe { CryptProtectData(&mut input,ptr::null(),ptr::null_mut(),
                ptr::null_mut(),ptr::null_mut(),CRYPTPROTECT_UI_FORBIDDEN,&mut output) };
            assert_ne!(ok,0,"CryptProtectData test environment unavailable");
            let v=unsafe{std::slice::from_raw_parts(output.pb_data,output.cb_data as usize)}.to_vec();
            unsafe{LocalFree(output.pb_data as *mut c_void);}
            v
        }
        #[test]
        fn authentic_dpapi_user_scope_roundtrip_with_synthetic_token(){
            // No installed or user token accessed by this test.
            let value="a".repeat(64);
            let protected=encrypt_for_test(value.as_bytes());
            assert_ne!(protected,value.as_bytes());
            assert_eq!(decrypt(&protected).unwrap(),value);
        }
        #[test]
        fn corrupt_dpapi_blob_is_rejected_fail_closed(){
            assert!(decrypt(&[7u8;128]).is_err());
            assert_eq!(decrypt(&[0u8;2]).unwrap_err(),"dpapi_ciphertext_size_invalid");
        }
    }
}
#[cfg(windows)]
pub use windows::{read_token,has_screen_consent};
#[cfg(not(windows))]
pub fn read_token()->Result<String,&'static str>{Err("windows_only")}
