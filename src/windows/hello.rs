use crate::account::{HelloAsk, HelloNew, Json};
use crate::desktop::wide;
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD as BASE64};
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Networking::WindowsWebServices::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows_sys::core::{BOOL, HRESULT, PCWSTR, w};

const WAIT_MS: u32 = 120_000;

type Make = unsafe extern "system" fn(
    HWND,
    *const WEBAUTHN_RP_ENTITY_INFORMATION,
    *const WEBAUTHN_USER_ENTITY_INFORMATION,
    *const WEBAUTHN_COSE_CREDENTIAL_PARAMETERS,
    *const WEBAUTHN_CLIENT_DATA,
    *const WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS,
    *mut *mut WEBAUTHN_CREDENTIAL_ATTESTATION,
) -> HRESULT;
type Sign = unsafe extern "system" fn(
    HWND,
    PCWSTR,
    *const WEBAUTHN_CLIENT_DATA,
    *const WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS,
    *mut *mut WEBAUTHN_ASSERTION,
) -> HRESULT;

type Found = unsafe extern "system" fn() -> isize;
type Ready = unsafe extern "system" fn(*mut BOOL) -> HRESULT;
type FreeMade = unsafe extern "system" fn(*const WEBAUTHN_CREDENTIAL_ATTESTATION);
type FreeSigned = unsafe extern "system" fn(*const WEBAUTHN_ASSERTION);

struct Library {
    ready: Ready,
    make: Make,
    sign: Sign,
    free_made: FreeMade,
    free_signed: FreeSigned,
}

fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| unsafe {
            let dll = LoadLibraryExW(w!("webauthn.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if dll.is_null() {
                return None;
            }
            macro_rules! find {
                ($name:literal as $kind:ty) => {
                    std::mem::transmute::<Found, $kind>(GetProcAddress(dll, concat!($name, "\0").as_ptr())?)
                };
            }
            Some(Library {
                ready: find!("WebAuthNIsUserVerifyingPlatformAuthenticatorAvailable" as Ready),
                make: find!("WebAuthNAuthenticatorMakeCredential" as Make),
                sign: find!("WebAuthNAuthenticatorGetAssertion" as Sign),
                free_made: find!("WebAuthNFreeCredentialAttestation" as FreeMade),
                free_signed: find!("WebAuthNFreeAssertion" as FreeSigned),
            })
        })
        .as_ref()
}

fn is_ready() -> bool {
    let mut yes = 0;
    library().is_some_and(|l| unsafe { (l.ready)(&mut yes) } >= 0 && yes != 0)
}

pub fn ready(done: impl FnOnce() + Send + 'static) -> Option<bool> {
    static KNOWN: AtomicU8 = AtomicU8::new(0);
    const LOOKING: u8 = 1;
    match KNOWN.compare_exchange(0, LOOKING, Ordering::Relaxed, Ordering::Relaxed) {
        Ok(_) => {
            std::thread::spawn(move || {
                KNOWN.store(2 + u8::from(is_ready()), Ordering::Relaxed);
                done();
            });
            None
        }
        Err(LOOKING) => None,
        Err(found) => Some(found == 3),
    }
}

fn our_window() -> HWND {
    unsafe {
        let front = GetForegroundWindow();
        let mut owner = 0;
        GetWindowThreadProcessId(front, &mut owner);
        if owner == std::process::id() { front } else { null_mut() }
    }
}

fn trouble(code: HRESULT) -> String {
    match code as u32 {
        0x8009_0036 | 0x8007_04C7 | 0x8007_05B4 => "Windows Hello was closed before it was done. Try again, or use another way.".into(),
        0x8009_0011 | 0x8009_000D | 0x8009_0016 => {
            "Windows Hello doesn't know this account on this PC any more. Use another way, then turn it on again.".into()
        }
        0x8007_0032 | 0x8009_0029 => {
            "Windows Hello isn't set up on this PC. You can do that in Windows' own settings, under Sign-in options.".into()
        }
        other => format!("Windows Hello didn't work ({other:08X}). Use another way."),
    }
}

fn words(what: &str, challenge: &str, rp: &str) -> Vec<u8> {
    serde_json::json!({ "type": format!("webauthn.{what}"), "challenge": challenge, "origin": format!("https://{rp}"), "crossOrigin": false })
        .to_string()
        .into_bytes()
}

fn client_data(words: &mut [u8]) -> WEBAUTHN_CLIENT_DATA {
    WEBAUTHN_CLIENT_DATA {
        dwVersion: 1,
        cbClientDataJSON: words.len() as u32,
        pbClientDataJSON: words.as_mut_ptr(),
        pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
    }
}

unsafe fn copied(from: *const u8, len: u32) -> String {
    if from.is_null() { String::new() } else { BASE64.encode(unsafe { std::slice::from_raw_parts(from, len as usize) }) }
}

pub fn create(ask: &HelloNew) -> Result<Json, String> {
    let library = library().ok_or_else(|| trouble(0x8007_0032_u32 as i32))?;
    let (rp, name) = (wide(&ask.rp), wide(&ask.name));
    let mut id = ask.user.clone().into_bytes();
    let mut said = words("create", &ask.challenge, &ask.rp);
    let place = WEBAUTHN_RP_ENTITY_INFORMATION { dwVersion: 1, pwszId: rp.as_ptr(), pwszName: w!("MimiClip"), pwszIcon: null() };
    let person = WEBAUTHN_USER_ENTITY_INFORMATION {
        dwVersion: 1,
        cbId: id.len() as u32,
        pbId: id.as_mut_ptr(),
        pwszName: name.as_ptr(),
        pwszIcon: null(),
        pwszDisplayName: name.as_ptr(),
    };
    let mut kinds = [WEBAUTHN_COSE_ALGORITHM_ECDSA_P256_WITH_SHA256, WEBAUTHN_COSE_ALGORITHM_RSASSA_PKCS1_V1_5_WITH_SHA256]
        .map(|way| WEBAUTHN_COSE_CREDENTIAL_PARAMETER { dwVersion: 1, pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY, lAlg: way });
    let kinds =
        WEBAUTHN_COSE_CREDENTIAL_PARAMETERS { cCredentialParameters: kinds.len() as u32, pCredentialParameters: kinds.as_mut_ptr() };
    let how = WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS {
        dwVersion: 1,
        dwTimeoutMilliseconds: WAIT_MS,
        dwAuthenticatorAttachment: WEBAUTHN_AUTHENTICATOR_ATTACHMENT_PLATFORM,
        dwUserVerificationRequirement: WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
        dwAttestationConveyancePreference: WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE,
        ..Default::default()
    };
    let mut made = null_mut();
    unsafe {
        let code = (library.make)(our_window(), &place, &person, &kinds, &client_data(&mut said), &how, &mut made);
        if code < 0 || made.is_null() {
            return Err(trouble(code));
        }
        let auth = copied((*made).pbAuthenticatorData, (*made).cbAuthenticatorData);
        (library.free_made)(made);
        Ok(serde_json::json!({ "data": BASE64.encode(&said), "auth": auth }))
    }
}

pub fn sign(ask: &HelloAsk) -> Result<Json, String> {
    let library = library().ok_or_else(|| trouble(0x8007_0032_u32 as i32))?;
    let rp = wide(&ask.rp);
    let mut said = words("get", &ask.challenge, &ask.rp);
    let mut ids: Vec<Vec<u8>> = ask.keys.iter().filter_map(|k| BASE64.decode(k).ok()).collect();
    let mut keys: Vec<WEBAUTHN_CREDENTIAL> = ids
        .iter_mut()
        .map(|id| WEBAUTHN_CREDENTIAL {
            dwVersion: 1,
            cbId: id.len() as u32,
            pbId: id.as_mut_ptr(),
            pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
        })
        .collect();
    if keys.is_empty() {
        return Err(trouble(0x8009_0011_u32 as i32));
    }
    let how = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS {
        dwVersion: 1,
        dwTimeoutMilliseconds: WAIT_MS,
        CredentialList: WEBAUTHN_CREDENTIALS { cCredentials: keys.len() as u32, pCredentials: keys.as_mut_ptr() },
        dwAuthenticatorAttachment: WEBAUTHN_AUTHENTICATOR_ATTACHMENT_PLATFORM,
        dwUserVerificationRequirement: WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
        ..Default::default()
    };
    let mut signed = null_mut();
    unsafe {
        let code = (library.sign)(our_window(), rp.as_ptr(), &client_data(&mut said), &how, &mut signed);
        if code < 0 || signed.is_null() {
            return Err(trouble(code));
        }
        let s = &*signed;
        let (auth, sig) = (copied(s.pbAuthenticatorData, s.cbAuthenticatorData), copied(s.pbSignature, s.cbSignature));
        let id = copied(s.Credential.pbId, s.Credential.cbId);
        (library.free_signed)(signed);
        Ok(serde_json::json!({ "id": id, "data": BASE64.encode(&said), "auth": auth, "sig": sig }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_hello_can_be_asked_about() {
        assert!(library().is_some(), "every Windows since 2019 has it");
        println!("ready on this PC: {}", is_ready());
        let nobody = HelloAsk { rp: "localhost".into(), ..Default::default() };
        assert!(sign(&nobody).unwrap_err().contains("doesn't know this account"), "nothing pops up without a key to use");
        let said: Json = serde_json::from_slice(&words("get", "abc", "mimiclip.cc")).unwrap();
        assert_eq!((said["type"].as_str(), said["origin"].as_str()), (Some("webauthn.get"), Some("https://mimiclip.cc")));
        assert!(trouble(0x8009_0036_u32 as i32).contains("closed") && trouble(0x8000_4005_u32 as i32).contains("80004005"));
    }
}
