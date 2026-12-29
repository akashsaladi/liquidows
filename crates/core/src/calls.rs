//! A call that a program shows in a window of its own, without a word to Windows. What it is made of tells who it is and what to press.
//! The parts are told apart by the names the program gives them inside, as the words on them are in the language of the user.

/// One part of a window, in the order they are read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub button: bool,
    /// What the program calls it.
    pub id: String,
    /// What it says.
    pub name: String,
}
/// A program that does so, and what its parts are called.
pub struct Program {
    pub exe: &'static str,
    /// The words on the button that takes the call. They are only there while it rings.
    pub yes: &'static str,
    pub who: &'static str,
    pub what: &'static str,
}
const KNOWN: [Program; 1] = [Program { exe: "WhatsApp.Root.exe", yes: "AcceptCallButtonText", who: "ConvoName", what: "CallType" }];

pub fn program(path: &str) -> Option<&'static Program> {
    let file = path.rsplit(['\\', '/']).next()?;
    KNOWN.iter().find(|p| p.exe.eq_ignore_ascii_case(file))
}

/// Somebody is calling.
#[derive(Clone, Debug, PartialEq)]
pub struct Ringing {
    pub who: String,
    pub what: String,
    /// Which part takes the call, and which one turns it down.
    pub yes: usize,
    pub no: Option<usize>,
}
impl Program {
    /// Nothing if it does not ring, or not any more.
    pub fn ringing(&self, parts: &[Part]) -> Option<Ringing> {
        let at = parts.iter().position(|p| p.id == self.yes)?;
        // The words lie on their button. The one to turn it down has no name of its own and comes next.
        let yes = parts[..at].iter().rposition(|p| p.button)?;
        let no = parts[at..].iter().position(|p| p.button).map(|i| at + i);
        let says = |id: &str| parts.iter().find(|p| p.id == id).map(|p| p.name.trim().to_string()).unwrap_or_default();
        Some(Ringing { who: says(self.who), what: says(self.what), yes, no })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(all: &[(bool, &str, &str)]) -> Vec<Part> {
        all.iter().map(|p| Part { button: p.0, id: p.1.into(), name: p.2.into() }).collect()
    }
    /// As WhatsApp 2.2650 has it, but for the name.
    fn rings() -> Vec<Part> {
        parts(&[
            (true, "Minimize", "Minimize"),
            (true, "Maximize", "Maximize"),
            (true, "Close", "Close"),
            (false, "WhatsAppLogo", ""),
            (false, "WhatsAppLabel", "WhatsApp"),
            (false, "AvatarPicture", ""),
            (false, "ConvoName", "Ada Lovelace"),
            (false, "CallType", "Voice call"),
            (true, "VoiceOnlyMicMuteBUtton", "Mute microphone"),
            (false, "", ""),
            (true, "", "Device settings"),
            (true, "", "Accept call"),
            (false, "", ""),
            (false, "AcceptCallButtonText", "Accept"),
            (true, "", "Decline call"),
            (false, "", ""),
        ])
    }

    #[test]
    fn knows_a_call_by_its_parts() {
        let p = program(r"C:\Program Files\WindowsApps\5319275A.51895FA4EA97F_2.2650.100.0_x64__cv1g1gvanyjgm\WhatsApp.Root.exe").unwrap();
        let (all, r) = (rings(), p.ringing(&rings()).unwrap());
        assert_eq!((r.who.as_str(), r.what.as_str()), ("Ada Lovelace", "Voice call"));
        assert_eq!((all[r.yes].name.as_str(), all[r.no.unwrap()].name.as_str()), ("Accept call", "Decline call"));
        assert!(program(r"C:\Windows\explorer.exe").is_none() && program("").is_none());
    }
    #[test]
    fn a_call_that_goes_on_does_not_ring() {
        let p = &KNOWN[0];
        let on = parts(&[(true, "Close", "Close"), (false, "CallerTextBlock", "Ada Lovelace"), (false, "CallStatusText", "00:04"), (true, "NewEndCallButton", "End call")]);
        assert_eq!(p.ringing(&on), None);
        assert_eq!(p.ringing(&[]), None);
    }
    #[test]
    fn does_not_guess() {
        let p = &KNOWN[0];
        // Words without a button in front of them.
        assert_eq!(p.ringing(&parts(&[(false, "AcceptCallButtonText", "Accept"), (true, "", "Decline call")])), None);
        // No way to turn it down.
        let r = p.ringing(&parts(&[(true, "", "Accept call"), (false, "AcceptCallButtonText", "Accept")])).unwrap();
        assert_eq!((r.yes, r.no, r.who.as_str()), (0, None, ""));
    }
}
