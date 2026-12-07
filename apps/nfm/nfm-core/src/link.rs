//! Détection des liens de visio dans un événement (spec : « Détection des liens de visio »).
//!
//! Ordre de recherche : champ URL, puis lieu, puis notes ; le premier lien reconnu gagne.
//! Les « Safe Links » d'Outlook sont décodés avant la recherche.

use std::borrow::Cow;
use std::sync::LazyLock;

use percent_encoding::percent_decode_str;
use regex::Regex;

/// Services de visio reconnus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Service {
    Teams,
    Zoom,
    Meet,
    Webex,
    Whereby,
    Jitsi,
    FaceTime,
    /// Un autre lien web (page d'accueil, document…) : on l'ouvre dans le navigateur.
    Web,
}

impl Service {
    /// Nom affiché.
    pub fn name(self) -> &'static str {
        match self {
            Self::Teams => "Microsoft Teams",
            Self::Zoom => "Zoom",
            Self::Meet => "Google Meet",
            Self::Webex => "Webex",
            Self::Whereby => "Whereby",
            Self::Jitsi => "Jitsi",
            Self::FaceTime => "FaceTime",
            Self::Web => "le navigateur",
        }
    }

    /// Un service de visio (sinon, un simple lien web).
    pub fn is_video(self) -> bool {
        self != Self::Web
    }
}

/// Un lien de visio reconnu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoLink {
    pub service: Service,
    /// URL web d'origine (https).
    pub url: String,
}

/// Caractères admis dans une URL repérée au milieu d'un texte.
const U: &str = r#"[^\s<>"'()\[\]{}]"#;

static PATTERNS: LazyLock<Vec<(Service, Regex)>> = LazyLock::new(|| {
    let p = |service, pattern: String| {
        (
            service,
            Regex::new(&format!("(?i){pattern}")).expect("motif valide"),
        )
    };
    vec![
        p(
            Service::Teams,
            format!(r"https://teams\.microsoft\.com/l/meetup-join/{U}+"),
        ),
        p(
            Service::Teams,
            format!(r"https://teams\.live\.com/meet/{U}+"),
        ),
        p(
            Service::Zoom,
            format!(r"https://(?:[a-z0-9-]+\.)*zoom\.us/(?:j|my)/{U}+"),
        ),
        p(
            Service::Meet,
            r"https://meet\.google\.com/[a-z]{3}-[a-z]{4}-[a-z]{3}\b".to_owned(),
        ),
        p(
            Service::Webex,
            format!(r"https://(?:[a-z0-9-]+\.)+webex\.com/(?:meet/|{U}*/j\.php\?){U}+"),
        ),
        p(
            Service::Whereby,
            format!(r"https://(?:[a-z0-9-]+\.)?whereby\.com/{U}+"),
        ),
        p(Service::Jitsi, format!(r"https://meet\.jit\.si/{U}+")),
        p(
            Service::FaceTime,
            format!(r"https://facetime\.apple\.com/join{U}*"),
        ),
    ]
});

static SAFE_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"(?i)https://[a-z0-9.-]*safelinks\.protection\.outlook\.com/?\?{U}*?\burl=([^&\s<>\x22']+){U}*"))
        .expect("motif valide")
});

/// Remplace chaque « Safe Link » d'Outlook par l'URL réelle qu'il enveloppe.
pub fn unwrap_safe_links(text: &str) -> Cow<'_, str> {
    SAFE_LINK.replace_all(text, |caps: &regex::Captures<'_>| {
        percent_decode_str(&caps[1])
            .decode_utf8_lossy()
            .into_owned()
    })
}

/// Premier lien de visio dans un texte.
pub fn find_in(text: &str) -> Option<VideoLink> {
    let text = unwrap_safe_links(text);
    PATTERNS
        .iter()
        .filter_map(|(service, re)| re.find(&text).map(|m| (m.start(), *service, m.as_str())))
        .min_by_key(|(start, _, _)| *start)
        .map(|(_, service, url)| VideoLink {
            service,
            url: trim_trailing(url).to_owned(),
        })
}

static WEB: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?i)https?://{U}+")).expect("motif valide"));

/// Premier lien web quelconque d'un texte.
fn find_web(text: &str) -> Option<VideoLink> {
    let text = unwrap_safe_links(text);
    WEB.find(&text).map(|m| VideoLink {
        service: Service::Web,
        url: trim_trailing(m.as_str()).to_owned(),
    })
}

/// Cherche un lien de visio dans l'URL, puis le lieu, puis les notes ; à défaut,
/// le premier lien web, dans le même ordre.
pub fn detect(url: Option<&str>, location: Option<&str>, notes: Option<&str>) -> Option<VideoLink> {
    let fields = [url, location, notes];
    fields
        .into_iter()
        .flatten()
        .find_map(find_in)
        .or_else(|| fields.into_iter().flatten().find_map(find_web))
}

/// Ponctuation de fin de phrase collée à l'URL.
fn trim_trailing(url: &str) -> &str {
    url.trim_end_matches(['.', ',', ';', ':', '!', '?'])
}

static ZOOM_JOIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^https://((?:[a-z0-9-]+\.)*zoom\.us)/j/(\d+)(?:\?(?:.*&)?pwd=([^&#]+))?")
        .expect("motif valide")
});

impl VideoLink {
    /// Lien qui ouvre directement l'app native (Teams, Zoom) plutôt que le navigateur.
    /// `None` si le service n'en a pas : on ouvre alors l'URL web.
    pub fn app_url(&self) -> Option<String> {
        match self.service {
            Service::Teams => {
                const HOST: &str = "https://teams.microsoft.com/";
                let is_work_teams = self
                    .url
                    .get(..HOST.len())
                    .is_some_and(|p| p.eq_ignore_ascii_case(HOST));
                // teams.live.com (Teams perso) n'a pas d'équivalent msteams: fiable.
                is_work_teams.then(|| format!("msteams:{}", &self.url[HOST.len() - 1..]))
            }
            Service::Zoom => {
                let caps = ZOOM_JOIN.captures(&self.url)?;
                let mut url = format!(
                    "zoommtg://{}/join?action=join&confno={}",
                    &caps[1], &caps[2]
                );
                if let Some(pwd) = caps.get(3) {
                    url.push_str("&pwd=");
                    url.push_str(pwd.as_str());
                }
                Some(url)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(text: &str) -> Option<Service> {
        find_in(text).map(|l| l.service)
    }

    #[test]
    fn teams() {
        let url = "https://teams.microsoft.com/l/meetup-join/19%3ameeting_abc%40thread.v2/0?context=%7b%7d";
        assert_eq!(find_in(&format!("Rejoindre : {url}")).unwrap().url, url);
        assert_eq!(
            service("https://teams.live.com/meet/9876543210"),
            Some(Service::Teams)
        );
        assert_eq!(
            service("https://teams.microsoft.com/fr-fr/microsoft-teams/download-app"),
            None
        );
    }

    #[test]
    fn zoom() {
        assert_eq!(
            service("https://us02web.zoom.us/j/81234567890?pwd=abc"),
            Some(Service::Zoom)
        );
        assert_eq!(service("https://zoom.us/my/chris"), Some(Service::Zoom));
        assert_eq!(service("https://zoom.us/pricing"), None);
    }

    #[test]
    fn meet() {
        assert_eq!(
            service("meet.google.com → https://meet.google.com/abc-defg-hij"),
            Some(Service::Meet)
        );
        assert_eq!(service("https://meet.google.com/landing"), None);
    }

    #[test]
    fn webex() {
        assert_eq!(
            service("https://acme.webex.com/meet/chris"),
            Some(Service::Webex)
        );
        assert_eq!(
            service("https://acme.webex.com/acme/j.php?MTID=m1234"),
            Some(Service::Webex)
        );
        assert_eq!(service("https://www.webex.com/pricing"), None);
    }

    #[test]
    fn whereby_and_jitsi() {
        assert_eq!(
            service("https://whereby.com/equipe-produit"),
            Some(Service::Whereby)
        );
        assert_eq!(service("https://meet.jit.si/NFMDemo"), Some(Service::Jitsi));
        assert_eq!(service("https://jit.si/about"), None);
        assert_eq!(service("https://wherebyfoo.org/x"), None);
    }

    #[test]
    fn facetime() {
        assert_eq!(
            service("https://facetime.apple.com/join#v=1&p=abc"),
            Some(Service::FaceTime)
        );
        assert_eq!(service("https://apple.com/facetime"), None);
    }

    #[test]
    fn no_link_at_all() {
        assert_eq!(find_in("Salle 4B, 2e étage"), None);
    }

    #[test]
    fn trailing_punctuation_is_dropped() {
        let link = find_in("Lien : https://meet.jit.si/NFMDemo.").unwrap();
        assert_eq!(link.url, "https://meet.jit.si/NFMDemo");
    }

    #[test]
    fn angle_brackets_are_not_part_of_the_url() {
        let link = find_in("<https://zoom.us/j/123456789>").unwrap();
        assert_eq!(link.url, "https://zoom.us/j/123456789");
    }

    #[test]
    fn earliest_link_in_text_wins() {
        let text = "Zoom https://zoom.us/j/1 ou Meet https://meet.google.com/abc-defg-hij";
        assert_eq!(service(text), Some(Service::Zoom));
    }

    #[test]
    fn outlook_safe_links_are_decoded() {
        let wrapped = "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fteams.microsoft.com%2Fl%2Fmeetup-join%2F19%253ameeting_x%2540thread.v2%2F0&data=05%7C01&reserved=0";
        let link = find_in(wrapped).unwrap();
        assert_eq!(link.service, Service::Teams);
        assert_eq!(
            link.url,
            "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0"
        );
    }

    #[test]
    fn search_order_is_url_then_location_then_notes() {
        let url = Some("https://zoom.us/j/1");
        let location = Some("https://meet.google.com/abc-defg-hij");
        let notes = Some("https://meet.jit.si/x");
        assert_eq!(detect(url, location, notes).unwrap().service, Service::Zoom);
        assert_eq!(
            detect(None, location, notes).unwrap().service,
            Service::Meet
        );
        assert_eq!(
            detect(Some("https://example.com"), Some("Salle 2"), notes)
                .unwrap()
                .service,
            Service::Jitsi
        );
        assert_eq!(detect(None, None, None), None);
    }

    #[test]
    fn any_other_link_can_be_opened() {
        let link = detect(None, Some("https://zoom.us/fr/signin#/login"), None).unwrap();
        assert_eq!(link.service, Service::Web);
        assert_eq!(link.url, "https://zoom.us/fr/signin#/login");
        assert!(!link.service.is_video());
        assert_eq!(link.app_url(), None);
        // Une visio gagne toujours, même plus loin.
        let link = detect(
            Some("https://example.com"),
            None,
            Some("Lien : https://meet.jit.si/x."),
        )
        .unwrap();
        assert_eq!(link.service, Service::Jitsi);
        let link = detect(None, Some("Voir http://intranet/salle-2."), None).unwrap();
        assert_eq!(link.url, "http://intranet/salle-2");
        assert_eq!(detect(None, Some("Salle 2"), None), None);
    }

    #[test]
    fn native_app_urls() {
        let teams = find_in("https://teams.microsoft.com/l/meetup-join/19%3ameeting_x/0").unwrap();
        assert_eq!(
            teams.app_url().unwrap(),
            "msteams:/l/meetup-join/19%3ameeting_x/0"
        );
        let zoom = find_in("https://acme.zoom.us/j/81234567890?pwd=s3cr3t").unwrap();
        assert_eq!(
            zoom.app_url().unwrap(),
            "zoommtg://acme.zoom.us/join?action=join&confno=81234567890&pwd=s3cr3t"
        );
        let zoom_my = find_in("https://zoom.us/my/chris").unwrap();
        assert_eq!(zoom_my.app_url(), None);
        let meet = find_in("https://meet.google.com/abc-defg-hij").unwrap();
        assert_eq!(meet.app_url(), None);
        let live = find_in("https://teams.live.com/meet/123").unwrap();
        assert_eq!(live.app_url(), None);
    }
}
