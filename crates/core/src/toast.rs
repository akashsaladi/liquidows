//! What a notification says and shows, taken from its original text (XML).

/// The words in it, one entry for each piece of text that is not empty.
pub fn lines(xml: &str) -> Vec<String> {
    let mut out = vec![];
    // Buttons and fields come after the visible part.
    let mut rest = &xml[..xml.find("</visual").unwrap_or(xml.len())];
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end + 1..]);
        rest = after;
        if tag.ends_with('/') || !tag.is_empty() && !tag.starts_with(char::is_whitespace) {
            continue;
        }
        let Some(n) = after.find("</text") else { break };
        let words = match after[..n].trim().strip_prefix("<![CDATA[").and_then(|t| t.strip_suffix("]]>")) {
            Some(t) => t.trim().to_string(),
            None => plain(&after[..n]).trim().to_string(),
        };
        rest = &after[n..];
        if !words.is_empty() {
            // However a file ends its lines, XML has only one way.
            out.push(words.replace("\r\n", "\n"));
        }
    }
    out
}
/// A `>` inside of quotes does not end a tag.
fn end_of_tag(s: &str) -> Option<usize> {
    let mut quote = None;
    s.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
        None
    })
}

/// A picture shown beside the words, usually whoever wrote them.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub path: String,
    pub round: bool,
}

/// The picture that stands in for the app's icon, if it is a file on this PC.
pub fn face(xml: &str) -> Option<Face> {
    let mut rest = xml;
    while let Some(i) = rest.find("<image") {
        rest = &rest[i + 6..];
        let tag = &rest[..rest.find('>')?];
        if attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("appLogoOverride")) {
            let path = file(&attr(tag, "src")?)?;
            return Some(Face { path, round: attr(tag, "hint-crop").is_some_and(|c| c.eq_ignore_ascii_case("circle")) });
        }
    }
    None
}

/// Where a click on it leads, if that is an address anybody can open. Everything else in `launch` is
/// for the program that sent it.
pub fn link(xml: &str) -> Option<String> {
    let rest = &xml[xml.find("<toast")? + 6..];
    let tag = &rest[..end_of_tag(rest)?];
    if !tag.starts_with(char::is_whitespace) || !attr(tag, "activationType")?.eq_ignore_ascii_case("protocol") {
        return None;
    }
    attr(tag, "launch").filter(|l| is_link(l))
}
/// What its own program wants to hear when somebody clicks it.
pub fn launch(xml: &str) -> Option<String> {
    let rest = &xml[xml.find("<toast")? + 6..];
    let tag = &rest[..end_of_tag(rest)?];
    let own = tag.starts_with(char::is_whitespace) && !attr(tag, "activationType").is_some_and(|t| t.eq_ignore_ascii_case("protocol"));
    attr(tag, "launch").filter(|l| own && !l.is_empty())
}
/// What sort of notification it is, as far as it matters for who shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Plain,
    /// Somebody is calling.
    Call,
    /// Somebody has called, on a phone.
    Missed,
    /// A text message on a phone.
    Text,
    Reminder,
    /// An alarm clock, and everything else Windows never keeps to itself.
    Alarm,
}
/// `urgent` says whether the sender may be urgent; not all that say so may. `tag` is what the program calls it.
pub fn kind(xml: &str, tag: &str, urgent: impl FnOnce() -> bool) -> Kind {
    let tag_of = || {
        let rest = &xml[xml.find("<toast")? + 6..];
        Some(&rest[..end_of_tag(rest)?])
    };
    let head = tag_of().unwrap_or_default();
    // There are two ways to say that.
    let hurry = attr(head, "isUrgent").is_some_and(|u| u.eq_ignore_ascii_case("true"));
    match attr(head, "scenario").unwrap_or_default().to_ascii_lowercase().as_str() {
        "alarm" | "systemdialog" => Kind::Alarm,
        s if (s == "urgent" || hurry) && urgent() => Kind::Alarm,
        "incomingcall" => Kind::Call,
        "reminder" => Kind::Reminder,
        _ if tag.contains("XDeviceIncomingCall") => Kind::Call,
        _ if tag.contains("XDeviceMissedCall") => Kind::Missed,
        _ if tag.contains("XDeviceIncomingSMS") => Kind::Text,
        _ => Kind::Plain,
    }
}

/// A button of a notification.
#[derive(Clone, Debug, PartialEq)]
pub struct Button {
    /// In the words of its program.
    pub label: String,
    /// What the program wants to hear when it is pressed, or an address if it is a `link`.
    pub says: String,
    pub link: bool,
    /// Yes or no, if the program tells: to take a call, or to turn it down.
    pub yes: Option<bool>,
}
/// Those that can be pressed for the user. Not the ones of its menu, nor those Windows itself has an answer to.
pub fn buttons(xml: &str) -> Vec<Button> {
    let mut out = vec![];
    let mut rest = xml.find("<actions").map_or("", |i| &xml[i + 8..]);
    while let Some(i) = rest.find("<action") {
        rest = &rest[i + 7..];
        let Some(end) = end_of_tag(rest) else { break };
        let (tag, after) = (&rest[..end], &rest[end..]);
        rest = after;
        if !tag.starts_with(char::is_whitespace) || attr(tag, "placement").is_some_and(|p| p.eq_ignore_ascii_case("contextMenu")) {
            continue;
        }
        let how = attr(tag, "activationType").unwrap_or_default().to_ascii_lowercase();
        let link = how == "protocol";
        let says = attr(tag, "arguments").unwrap_or_default();
        let label = [attr(tag, "content"), attr(tag, "hint-toolTip")].into_iter().flatten().map(|l| l.trim().to_string()).find(|l| !l.is_empty());
        // One that belongs to a field to write in needs what is written there.
        let (Some(label), false) = (label, how == "system" || says.is_empty() || link && !is_link(&says) || attr(tag, "hint-inputId").is_some()) else { continue };
        let yes = match attr(tag, "hint-buttonStyle").unwrap_or_default().to_ascii_lowercase().as_str() {
            "success" => Some(true),
            "critical" => Some(false),
            _ => answer(&label).or_else(|| answer(&says)),
        };
        out.push(Button { label, says, link, yes });
    }
    out
}
/// Whether words mean that a call is taken or turned down, if they are clear about it. What a program writes for itself is mostly in English.
fn answer(words: &str) -> Option<bool> {
    let words = words.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|w| words.contains(w));
    let (yes, no) = (has(&["accept", "join"]) || words == "answer", has(&["decline", "reject", "ignore", "dismiss", "hangup", "hang up", "deny"]));
    (yes != no).then_some(yes)
}
/// Who takes the clicks on the notifications of an app, from the manifest of its package.
pub fn activator<'a>(manifest: &'a str, app: &str) -> Option<&'a str> {
    let mut rest = manifest;
    while let Some(i) = rest.find("<Application ") {
        rest = &rest[i + 12..];
        let end = rest.find("</Application>").unwrap_or(rest.len());
        if attr(&rest[..end_of_tag(rest)?], "Id").as_deref() == Some(app) {
            let v = rest[..end].split_once("ToastActivatorCLSID=\"")?.1;
            return v.split_once('"').map(|v| v.0);
        }
    }
    None
}
/// `ms-settings:…` or `https://…`, but no file and nothing that starts a program by its path.
fn is_link(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else { return false };
    // One letter is a drive.
    let named = scheme.len() > 1 && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    named && !["file", "shell"].iter().any(|n| scheme.eq_ignore_ascii_case(n))
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let mut at = 0;
    loop {
        let i = at + tag[at..].find(name)?;
        at = i + name.len();
        let Some(v) = tag[at..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        if !tag[..i].ends_with(char::is_whitespace) {
            continue;
        }
        let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let v = &v[1..];
        return Some(plain(&v[..v.find(q)?]));
    }
}
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').unwrap_or(0);
        let c = match rest.get(1..end).unwrap_or("") {
            "quot" => Some('"'),
            "apos" => Some('\''),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        };
        // Whatever it is instead stays as it is.
        out.push(c.unwrap_or('&'));
        rest = &rest[if c.is_some() { end + 1 } else { 1 }..];
    }
    out + rest
}
/// `C:\…` or `file:///C:/…`. Whatever would have to be fetched is left alone.
fn file(src: &str) -> Option<String> {
    let p = match src.get(..5) {
        Some(f) if f.eq_ignore_ascii_case("file:") => decode(src[5..].trim_start_matches('/')),
        _ => src.to_string(),
    };
    let p = p.replace('/', "\\");
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then_some(p)
}
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(c)) => {
                out.push(c);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_words() {
        let xml = &r#"<toast launch="a>b"><visual><binding template="ToastGeneric"><text hint-maxLines="1"> Ola &amp; Jan </text><text/><text></text>
            <image src="x"/><group><subgroup><text id='2' lang="a>b">1 &lt; 2 &#380;&#x142;&nbsp;</text></subgroup></group><text><![CDATA[a & b]]></text><text>c{end}d</text></binding></visual>
            <actions><input id="r" type="text"/><action content="x"/><text>no</text></actions></toast>"#
            .replace("{end}", "\r\n");
        assert_eq!(lines(xml), ["Ola & Jan", "1 < 2 żł&nbsp;", "a & b", "c\nd"]);
        for x in ["", "<text", "<text>", "<text>ą", "<texts>a</texts>", "<text a=\"", "<toast><visual/></toast>", "&", "<text>&</text"] {
            assert!(lines(x).iter().all(|l| l == "&"), "{x}");
        }
    }
    #[test]
    fn finds_who_wrote() {
        let f = |p: &str, round| Some(Face { path: p.into(), round });
        assert_eq!(face(r#"<toast><image placement="hero" src="C:\a.png"/><image placement="appLogoOverride" hint-crop="circle" src="C:\b &amp; c.png"/></toast>"#), f(r"C:\b & c.png", true));
        assert_eq!(face("<image src='file:///C%3A%5CTemp%5Cz%C4%85b.png' placement = 'appLogoOverride'/>"), f(r"C:\Temp\ząb.png", false));
        assert_eq!(face(r#"<image id="1" placement="appLogoOverride" src="C:\Temp/x"/>"#), f(r"C:\Temp\x", false));
    }
    #[test]
    fn finds_where_a_click_leads() {
        let to = |l: &str| Some(l.to_string());
        assert_eq!(launch(r#"<toast activationType="protocol" launch="ms-settings:printers"><visual/></toast>"#), None);
        assert_eq!(launch(r#"<toast launch="chat=a&amp;b=2"><visual/></toast>"#).as_deref(), Some("chat=a&b=2"));
        assert_eq!(launch(r#"<toast activationType="foreground" launch="x"/>"#).as_deref(), Some("x"));
        assert_eq!((launch("<toast/>"), launch("<toast launch=''/>"), launch("<toasts launch='x'/>")), (None, None, None));
        let m = r#"<Applications><Application Id="One"><x/></Application><Application Id="App" Executable="a.exe"><E><T ToastActivatorCLSID="50832ad8-226c"/></E></Application></Applications>"#;
        assert_eq!((activator(m, "App"), activator(m, "One"), activator(m, "Two")), (Some("50832ad8-226c"), None, None));
        assert_eq!(link(r#"<toast activationType="protocol" launch="ms-settings:printers"><visual/></toast>"#), to("ms-settings:printers"));
        assert_eq!(link("<?xml version='1.0'?><toast launch='https://example.com/?a=1&amp;b=>' scenario='reminder' activationType = 'Protocol'/>"), to("https://example.com/?a=1&b=>"));
        for x in [
            "",
            "<toast",
            "<toast>",
            "<toasts activationType=\"protocol\" launch=\"a-b:c\"/>",
            // Only the program itself knows what this means.
            r#"<toast launch="ms-settings:printers"/>"#,
            r#"<toast activationType="foreground" launch="ms-settings:printers"/>"#,
            r#"<toast activationType="protocol"/>"#,
            // A button leads somewhere else than the notification.
            r#"<toast><actions><action activationType="protocol" launch="ms-settings:printers"/></actions></toast>"#,
            // Nothing that would start a program or open a file.
            r#"<toast activationType="protocol" launch=""/>"#,
            r#"<toast activationType="protocol" launch="calc.exe"/>"#,
            r#"<toast activationType="protocol" launch="C:\Windows\notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="\\server\a.exe"/>"#,
            r#"<toast activationType="protocol" launch="File:///C:/Windows/notepad.exe"/>"#,
            r#"<toast activationType="protocol" launch="shell:AppsFolder\x"/>"#,
            r#"<toast activationType="protocol" launch=" ms-settings:printers"/>"#,
            r#"<toast activationType="protocol" launch="1a:b"/>"#,
        ] {
            assert_eq!(link(x), None, "{x}");
        }
    }
    #[test]
    fn tells_a_call_from_a_message() {
        let of = |xml: &str| kind(xml, "", || true);
        assert_eq!(of(r#"<toast launch="scenario=alarm"><visual/></toast>"#), Kind::Plain);
        assert_eq!(of("<?xml version='1.0'?><toast scenario='incomingCall'><visual/></toast>"), Kind::Call);
        assert_eq!((of(r#"<toast scenario="reminder"/>"#), of(r#"<toast scenario="Alarm">"#)), (Kind::Reminder, Kind::Alarm));
        assert_eq!((of(r#"<toast scenario="urgent"/>"#), kind(r#"<toast scenario="urgent"/>"#, "", || false)), (Kind::Alarm, Kind::Plain));
        assert_eq!((kind("<toast/>", "XDeviceIncomingCall-1", || true), kind("<toast/>", "XDeviceIncomingSMS", || true)), (Kind::Call, Kind::Text));
        assert_eq!((of(r#"<toast isUrgent="True"/>"#), of(r#"<toast isUrgent="false"/>"#)), (Kind::Alarm, Kind::Plain));
        assert_eq!((of(""), of("<toast"), of("<toast scenario=")), (Kind::Plain, Kind::Plain, Kind::Plain));
    }
    #[test]
    fn finds_the_buttons_of_a_call() {
        let b = |label: &str, says: &str, link, yes| Button { label: label.into(), says: says.into(), link, yes };
        let xml = r#"<toast scenario="incomingCall" useButtonStyle="true"><visual/><actions>
            <action content="Afwijzen" arguments="id=1&amp;a=x" hint-buttonStyle="Critical" activationType="foreground"/>
            <action content="" hint-toolTip="Opnemen > nu" arguments="id=1&amp;a=y" hint-buttonStyle="Success"/></actions></toast>"#;
        assert_eq!(buttons(xml), [b("Afwijzen", "id=1&a=x", false, Some(false)), b("Opnemen > nu", "id=1&a=y", false, Some(true))]);
        // Without colours the words tell, first those on the button. When they do not agree with themselves, it has none.
        let xml = r#"<actions><action content="Nein" arguments="action=reject_call"/><action content="Answer" arguments="7"/><action content="Later" arguments="8"/></actions>"#;
        assert_eq!(buttons(xml).iter().map(|b| b.yes).collect::<Vec<_>>(), [Some(false), Some(true), None]);
        let xml =
            r#"<actions><action content="Accept" arguments="accept=1&amp;dismiss=1"/><action content="Ja" arguments="accept=1&amp;dismiss=1"/><action content="Nee" arguments="answer=no"/></actions>"#;
        assert_eq!(buttons(xml).iter().map(|b| b.yes).collect::<Vec<_>>(), [Some(true), None, None]);
        let xml = r#"<actions><input id="t" type="text"/><action content="Send" arguments="s" hint-inputId="t"/><action content="Mute" arguments="m" placement="contextMenu"/>
            <action content="Snooze" arguments="snooze" activationType="system"/><action content="Run" arguments="C:\a.exe" activationType="protocol"/>
            <action content="Open" arguments="https://example.com/" activationType="protocol"/><action content="" arguments="x"/><action content="None"/></actions>"#;
        assert_eq!(buttons(xml), [b("Open", "https://example.com/", true, None)]);
        for x in ["", "<actions", "<actions><action", "<actions><action content=\"ą", "<action content='a' arguments='b'/>"] {
            assert_eq!(buttons(x), [], "{x}");
        }
    }
    #[test]
    fn leaves_the_rest_alone() {
        for x in [
            "",
            "<image",
            "<image >",
            r#"<image src="C:\a.png"/>"#,
            r#"<image placement="appLogoOverride" src="https://example.com/a.png"/>"#,
            r#"<image placement="appLogoOverride" src="ms-appx:///a.png"/>"#,
            r#"<image placement="appLogoOverride" src="\\server\a.png"/>"#,
            r#"<image placement="appLogoOverride" xsrc="C:\a.png"/>"#,
            "<image placement=\"appLogoOverride\" src=\"ą",
        ] {
            assert_eq!(face(x), None, "{x}");
        }
    }
}
