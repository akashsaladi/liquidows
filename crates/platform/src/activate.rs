//! Hands a click on a notification to the program that sent it, together with what that program wrote into it. So it opens
//! the chat or the page it was about, as if Windows had shown the notification itself.
use crate::apps::{package_place, start_menu};
use crate::util::reg_text;
use liquidows_core::toast::activator;
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Notifications::INotificationActivationCallback;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

/// Known to Windows by this name, but not to the bindings.
const ACTIVATOR: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 26 };
use windows::Win32::Foundation::PROPERTYKEY;

/// Whether the program took it. This may start the program, so it takes a while.
pub fn open(sender: &str, launch: &str) -> bool {
    unsafe {
        // It is to come to the front, and may only if whoever is there lets it.
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let (id, args) = (HSTRING::from(sender), HSTRING::from(launch));
        let r = match who(sender) {
            Some(class) => CoCreateInstance::<_, INotificationActivationCallback>(&class, None, CLSCTX_LOCAL_SERVER).and_then(|c| {
                let _ = CoAllowSetForegroundWindow(&c, None);
                c.Activate(&id, &args, &[])
            }),
            // Store apps without such a class are started with it instead.
            None if sender.contains('!') => {
                CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL).and_then(|m| m.ActivateApplication(&id, &args, AO_NONE)).map(|_| ())
            }
            None => return false,
        };
        if let Err(e) = &r {
            eprintln!("notification of {sender}: {e}");
        }
        r.is_ok()
    }
}

/// Press a button of a notification. Only a program with a class for it hears which one.
pub fn press(sender: &str, says: &str) -> bool {
    listens(sender) && open(sender, says)
}
pub fn listens(sender: &str) -> bool {
    who(sender).is_some()
}

/// The class that takes the clicks. There are three places to say so.
fn who(sender: &str) -> Option<GUID> {
    let guid = |s: &str| GUID::try_from(s.trim_matches(['{', '}'])).ok();
    let key = format!(r"Software\Classes\AppUserModelId\{sender}");
    if let Some(g) = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|r| guid(&reg_text(r, &key, "CustomActivator")?)) {
        return Some(g);
    }
    if let Some((_, app)) = sender.split_once('!') {
        let manifest = std::fs::read_to_string(PathBuf::from(package_place(sender)?).join("AppxManifest.xml")).ok()?;
        return guid(activator(&manifest, app)?);
    }
    start_menu().into_iter().find_map(|f| unsafe {
        let i: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(f.as_path()), None).ok()?;
        let id = i.GetString(&PKEY_AppUserModel_ID).map(crate::util::take).ok()?;
        (id == sender).then(|| i.GetCLSID(&ACTIVATOR).ok()).flatten()
    })
}
