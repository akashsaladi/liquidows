//! `sender [TITLE] [BODY] [SECONDS] [SCENARIO] [ring]`: shows a notification the way a chat program does, waits for a click on it and says what came
//! back. With `incomingCall` it has two buttons, as a call has. For trying `activate.rs` without anybody having to write a message. It leaves nothing behind.
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Notifications::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Notifications::*;

const NAME: &str = "Liquidows.Test.Sender";
const CLASS: GUID = GUID::from_u128(0x7b0c5d1e_2f43_4c0a_9d55_61d2c1a7e0f4);
const LAUNCH: &str = "chat=Ada Lovelace&message=42";
const BUTTONS: [(&str, &str, &str); 2] = [("Decline", "call=7&answer=no", "Critical"), ("Accept", "call=7&answer=yes", "Success")];

#[implement(INotificationActivationCallback)]
struct Clicked;
impl INotificationActivationCallback_Impl for Clicked_Impl {
    fn Activate(&self, id: &PCWSTR, args: &PCWSTR, _: *const NOTIFICATION_USER_INPUT_DATA, _: u32) -> Result<()> {
        let (id, args) = unsafe { (id.to_string().unwrap_or_default(), args.to_string().unwrap_or_default()) };
        println!(
            "clicked: {id} | {args} | {}",
            if args == LAUNCH {
                "exactly what was sent"
            } else if let Some(b) = BUTTONS.iter().find(|b| b.1 == args) {
                b.0
            } else {
                "SOMETHING ELSE"
            }
        );
        unsafe { PostQuitMessage(0) };
        Ok(())
    }
}
#[implement(IClassFactory)]
struct Factory;
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, _: Ref<IUnknown>, id: *const GUID, out: *mut *mut core::ffi::c_void) -> Result<()> {
        let c: IUnknown = Clicked.into();
        unsafe { c.query(id, out).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize, or: &str| a.get(i).cloned().unwrap_or(or.into());
    let key = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{NAME}"));
    let set = |name: PCWSTR, v: &str| unsafe {
        let v: Vec<u16> = v.encode_utf16().chain([0]).collect();
        RegSetKeyValueW(HKEY_CURRENT_USER, &key, name, REG_SZ.0, Some(v.as_ptr().cast()), v.len() as u32 * 2).ok()
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        set(w!("DisplayName"), "Test Chat")?;
        set(w!("CustomActivator"), &format!("{{{CLASS:?}}}"))?;
        let f: IClassFactory = Factory.into();
        let cookie = CoRegisterClassObject(&CLASS, &f, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)?;
        let xml = XmlDocument::new()?;
        let (launch, scenario) = (LAUNCH.replace('&', "&amp;"), arg(3, ""));
        let sound = if arg(4, "") == "ring" { "" } else { r#"<audio silent="true"/>"# };
        let more = if scenario.is_empty() { String::new() } else { format!(r#" scenario="{scenario}" useButtonStyle="true""#) };
        let buttons: String =
            BUTTONS.iter().filter(|_| scenario == "incomingCall").map(|b| format!(r#"<action content="{}" arguments="{}" hint-buttonStyle="{}"/>"#, b.0, b.1.replace('&', "&amp;"), b.2)).collect();
        xml.LoadXml(&HSTRING::from(format!(
            r#"<toast launch="{launch}"{more}><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual><actions>{buttons}</actions>{sound}</toast>"#,
            arg(0, "Ada Lovelace"),
            arg(1, "Are we still on for tomorrow?")
        )))?;
        let to = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(NAME))?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        to.Show(&toast)?;
        println!("shown");
        let end = Instant::now() + Duration::from_secs(arg(2, "20").parse().unwrap_or(20));
        let mut m = MSG::default();
        SetTimer(None, 0, 100, None);
        while Instant::now() < end && GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
        let _ = to.Hide(&toast);
        let _ = ToastNotificationManager::History().and_then(|h| h.ClearWithId(&HSTRING::from(NAME)));
        CoRevokeClassObject(cookie)?;
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &key);
    }
    println!("done");
    Ok(())
}
