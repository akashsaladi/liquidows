//! Windows keeps its own notifications to itself while the pill shows them. What there is to do about that, without doing it.
use crate::toast::Kind;

/// How much Windows keeps to itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Hush {
    /// What the user lets through in the settings of Windows still gets through: calls and reminders, unless they say otherwise.
    Most,
    /// Only alarms, and what is urgent, do.
    All,
}
impl Hush {
    /// From the end of what Windows calls it. Nothing for the one that lets everything through, and for none.
    pub fn read(profile: &str) -> Option<Hush> {
        match profile.rsplit('.').next().unwrap_or_default() {
            "" | "Unrestricted" => None,
            "PriorityOnly" => Some(Hush::Most),
            _ => Some(Hush::All),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Set(Hush),
    Clear,
}
/// `now` is what holds for the moment, and `ours` whether we have set it or Windows itself has, for a game, a film or the night. `user`
/// is the do not disturb of Windows, which is never touched.
pub fn step(want: Option<Hush>, user: Option<Hush>, now: Option<Hush>, ours: bool) -> Step {
    match want {
        Some(w) if ours && now.is_some() => {
            if now == want {
                Step::Nothing
            } else {
                Step::Set(w)
            }
        }
        // Windows is as quiet as that already, and says when it is over.
        Some(_) if now.or(user) >= want => Step::Nothing,
        Some(w) => Step::Set(w),
        None if ours && now.is_some() => Step::Clear,
        None => Step::Nothing,
    }
}

/// What the user lets through in the settings of Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Lets {
    pub calls: bool,
    pub texts: bool,
    pub reminders: bool,
    pub apps: Vec<String>,
}
impl Default for Lets {
    fn default() -> Self {
        Lets { calls: true, texts: true, reminders: true, apps: vec![] }
    }
}
/// How quiet Windows is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quiet {
    pub hush: Option<Hush>,
    /// How quiet it would be without us: the user has asked for it, or Windows has a reason of its own.
    pub anyway: Option<Hush>,
    pub lets: Lets,
}
impl Quiet {
    /// Does Windows show it all the same? Then the pill does not, or it would be there twice.
    pub fn shows(&self, kind: Kind, sender: &str) -> bool {
        let Some(h) = self.hush else { return true };
        let by_kind = match kind {
            Kind::Alarm => return true,
            Kind::Plain => false,
            Kind::Call | Kind::Missed => self.lets.calls,
            Kind::Text => self.lets.texts,
            Kind::Reminder => self.lets.reminders,
        };
        h == Hush::Most && (by_kind || self.lets.apps.iter().any(|a| a == sender))
    }
    /// Would Windows show it if it were not for us? Then a call has to ring here.
    pub fn owes(&self, kind: Kind, sender: &str) -> bool {
        !self.shows(kind, sender) && Quiet { hush: self.anyway, ..self.clone() }.shows(kind, sender)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Hush::*;

    #[test]
    fn knows_the_profiles() {
        let of = |p: &str| Hush::read(&if p.is_empty() { String::new() } else { format!("Microsoft.QuietHoursProfile.{p}") });
        assert_eq!((of(""), of("Unrestricted"), of("PriorityOnly"), of("AlarmsOnly")), (None, None, Some(Most), Some(All)));
        assert_eq!(of("SomethingNew"), Some(All), "better left alone");
        assert!(Some(All) > Some(Most) && Some(Most) > None);
    }
    #[test]
    fn hushes_and_gives_back() {
        assert_eq!(step(Some(Most), None, None, false), Step::Set(Most));
        // Windows still says who was last when nothing holds any more.
        assert_eq!(step(Some(Most), None, None, true), Step::Set(Most));
        assert_eq!(step(Some(Most), None, Some(Most), true), Step::Nothing);
        assert_eq!(step(None, None, Some(Most), true), Step::Clear);
        assert_eq!((step(None, None, None, false), step(None, None, None, true)), (Step::Nothing, Step::Nothing));
        // More or less of it, while it is ours.
        assert_eq!(step(Some(All), None, Some(Most), true), Step::Set(All));
        assert_eq!(step(Some(Most), None, Some(All), true), Step::Set(Most));
    }
    #[test]
    fn what_windows_has_set_itself_is_left_alone() {
        for want in [Some(Most), None] {
            assert_eq!(step(want, None, Some(Most), false), Step::Nothing);
            assert_eq!(step(want, None, Some(All), false), Step::Nothing);
        }
        assert_eq!(step(Some(All), None, Some(Most), false), Step::Set(All), "not quiet enough");
    }
    #[test]
    fn do_not_disturb_of_the_user_stays_theirs() {
        assert_eq!(step(Some(Most), Some(Most), None, false), Step::Nothing);
        assert_eq!(step(Some(All), Some(Most), None, false), Step::Set(All));
        assert_eq!(step(None, Some(Most), None, false), Step::Nothing);
    }
    #[test]
    fn everything_is_shown_once() {
        let q = |hush| Quiet { hush, anyway: None, lets: Lets { apps: vec!["game".into()], ..Lets::default() } };
        for (kind, most, all) in
            [(Kind::Plain, false, false), (Kind::Call, true, false), (Kind::Missed, true, false), (Kind::Text, true, false), (Kind::Reminder, true, false), (Kind::Alarm, true, true)]
        {
            assert_eq!((q(None).shows(kind, "a"), q(Some(Most)).shows(kind, "a"), q(Some(All)).shows(kind, "a")), (true, most, all), "{kind:?}");
        }
        assert_eq!((q(Some(Most)).shows(Kind::Plain, "game"), q(Some(All)).shows(Kind::Plain, "game")), (true, false));
        // Somebody does not want reminders during do not disturb. Then the pill has them.
        let mut own = q(Some(Most));
        own.lets.reminders = false;
        assert!(!own.shows(Kind::Reminder, "a") && own.shows(Kind::Call, "a") && own.shows(Kind::Alarm, "a"));
    }
    #[test]
    fn a_call_rings_once_and_only_if_it_may() {
        let rings = |hush, anyway, calls| Quiet { hush, anyway, lets: Lets { calls, ..Lets::default() } }.owes(Kind::Call, "a");
        assert!(!rings(None, None, true) && !rings(Some(Most), None, true), "Windows rings");
        assert!(rings(Some(All), None, true) && rings(Some(Most), None, false), "kept away by us alone");
        // The user has do not disturb on in Windows, with calls let through or not.
        assert!(rings(Some(All), Some(Most), true) && !rings(Some(All), Some(Most), false));
        assert!(!rings(Some(Most), Some(Most), false) && !rings(Some(All), Some(All), true));
    }
}
