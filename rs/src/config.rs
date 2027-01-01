//! The configuration, from environment variables. `MODE` says whether this is the Hammer of a tenant or the console.

use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, time::Duration};

use serde::Deserialize;
use url::Url;

use crate::{
    alerts::{MOST_PER_HOUR, Rules, Sending},
    arm::{self, is_subscription_id},
    bans::Guard,
    net::Net,
    seven,
    stops::{Limits, Patience},
    tokens::Identity,
    twilio,
    wording::{Language, Wording},
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ConfigError(String);

type Result<T> = std::result::Result<T, ConfigError>;

fn error(text: impl Into<String>) -> ConfigError {
    ConfigError(text.into())
}

/// The version of the image; a build on a developer's machine has none.
pub fn version() -> String {
    std::env::var("HAMMER_VERSION").unwrap_or_else(|_| "dev".to_owned())
}

pub const AUTHORITY: &str = "https://login.microsoftonline.com";
const DEFAULT_LISTEN: &str = "0.0.0.0:8080";
const DEFAULT_SCOPE: &str = "access";
const DEFAULT_ROLE_BAN: &str = "Hammer.Ban";
const DEFAULT_ROLE_STOP: &str = "Hammer.Stop";
const DEFAULT_ROLE_ALERT: &str = "Hammer.Alert";
const DEFAULT_ROLE_RECIPIENTS: &str = "Hammer.Recipients";
const DEFAULT_NOTICES_PER_HOUR: usize = 20;
/// The name of a Hammer stands in front of every SMS.
const MAX_ALERT_NAME: usize = 30;
/// What switches the alerts on, and everything that means something only with them.
const ALERT_SWITCH: &str = "ALERT_SMS";
const ALERT_VARIABLES: [&str; 7] = [
    "ALERT_NAME",
    "ALERT_LANGUAGE",
    "ALERT_MAX_PER_HOUR",
    "ALERT_SENDER",
    "ALERT_SMS_FILE",
    "ROLE_ALERT",
    "ROLE_RECIPIENTS",
];
/// What only a Hammer that sends through Twilio has.
const TWILIO_VARIABLES: [&str; 4] = [
    "TWILIO_ACCOUNT_SID",
    "TWILIO_API_KEY",
    "TWILIO_API_SECRET",
    "TWILIO_ENDPOINT",
];
/// What only a Hammer that sends through seven has.
const SEVEN_VARIABLES: [&str; 2] = ["SEVEN_API_KEY", "SEVEN_ENDPOINT"];
const FOR_TWILIO: &str = "is for a Hammer that sends through Twilio (ALERT_SMS=twilio)";
const FOR_SEVEN: &str = "is for a Hammer that sends through seven (ALERT_SMS=seven)";

/// Every variable that means something only with alerts.
fn alert_variables() -> impl Iterator<Item = &'static str> {
    let of_providers = TWILIO_VARIABLES.into_iter().chain(SEVEN_VARIABLES);
    ALERT_VARIABLES.into_iter().chain(of_providers)
}
const DEFAULT_MAX_BANS: usize = 9_500;
/// More would not fit into what a gateway reads on every request.
const MOST_BANS: usize = 100_000;
const DEFAULT_INTERVAL: Duration = Duration::from_secs(15);
const MAX_HAMMERS: usize = 50;
const MAX_NAME: usize = 100;

/// Who may call the Hammer of a tenant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignIn {
    /// Tokens of Microsoft Entra ID for the app registration of this Hammer.
    Entra(Box<Entra>),
    /// Everybody may do everything: only for a server that listens on this machine alone.
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entra {
    /// Where Microsoft Entra ID is, without a slash at the end.
    pub authority: String,
    pub tenant_id: String,
    /// What a token says it is for: the client ID of the app registration.
    pub audience: String,
    /// The scope a token of a person has to carry.
    pub scope: String,
    /// The role that allows banning and unbanning.
    pub role_ban: String,
    /// The role that allows stopping and starting.
    pub role_stop: String,
    /// The role that allows opening and ending alerts. Nothing when this Hammer has no alerts.
    pub role_alert: Option<String>,
    /// The role that allows reading and changing the list of recipients. Nothing when this Hammer has no alerts.
    pub role_recipients: Option<String>,
    /// What applications are called, by their object IDs. Tokens of applications carry no name.
    pub application_names: BTreeMap<String, String>,
    /// The client IDs of the applications people may sign in through. Empty: every application that has the scope.
    pub allowed_clients: Vec<String>,
}

impl Entra {
    /// Whether a person may come through the application with this client ID.
    pub fn allows_client(&self, client_id: Option<&str>) -> bool {
        let allowed = &self.allowed_clients;
        allowed.is_empty() || client_id.is_some_and(|id| allowed.iter().any(|known| known == id))
    }
}

/// Who may fetch the list of banned addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListAccess {
    /// Whoever reaches the server: the network has to keep others away.
    Open,
    /// Applications with a token for this Hammer, by their object IDs.
    Token { callers: Vec<String> },
}

/// Where the state is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Blob(Url),
    File(PathBuf),
}

/// Where the resources are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resources {
    /// The Azure Resource Manager at this address, without a slash at the end.
    Azure(String),
    /// Pretended resources in a file, for development.
    File(PathBuf),
}

/// Something that never appears in a log: it does not print itself.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// For the one request that needs it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Secret")
    }
}

/// Who sends the SMS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Provider {
    Twilio(twilio::Account),
    Seven(seven::Account),
    /// For development: every message is written to this file instead.
    File(PathBuf),
}

impl Provider {
    /// What `ALERT_SMS` calls it.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Twilio(_) => "twilio",
            Self::Seven(_) => "seven",
            Self::File(_) => "file",
        }
    }
}

/// Telling people by SMS. A Hammer without it has no alerts and tells nobody.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alerting {
    pub provider: Provider,
    pub wording: Wording,
    pub rules: Rules,
}

/// How fast the worker looks after what was ordered.
#[derive(Debug, Clone, Copy)]
pub struct Pace {
    /// So often it reads the state, and looks at what stops or starts.
    pub interval: Duration,
    /// So often it looks at what stands, to tell what somebody else started again.
    pub idle: Duration,
    /// So long it waits before it gives the same order again.
    pub repeat: Duration,
    /// Something that does not stop or start for this long is told about.
    pub stuck: Duration,
    /// Rounds that fail for this long are told about.
    pub failing: Duration,
    pub patience: Patience,
    pub sending: Sending,
}

#[derive(Debug, Clone)]
pub struct Tenant {
    pub sign_in: SignIn,
    pub guard: Guard,
    pub list_access: ListAccess,
    pub limits: Limits,
    pub place: Place,
    pub resources: Resources,
    /// Nothing when the state and the resources are files.
    pub identity: Option<Identity>,
    /// Nothing when this Hammer tells nobody by SMS.
    pub alerting: Option<Alerting>,
    pub pace: Pace,
}

/// The Hammer of one tenant, as the console knows it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hammer {
    /// A short name for addresses and logs.
    pub name: String,
    /// What people read.
    pub label: String,
    /// The address of its MCP server.
    pub url: Url,
    /// The scope a person's token for this Hammer has, such as `api://<client-id>/access`.
    #[serde(default)]
    pub scope: String,
}

/// How people sign in at the console. The tokens are for the Hammers; the console itself checks none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsoleSignIn {
    Entra {
        authority: String,
        tenant_id: String,
        /// The app registration of the web app.
        client_id: String,
    },
    /// Nobody signs in: only for Hammers that are open, too.
    Open,
}

#[derive(Debug, Clone)]
pub struct Console {
    pub sign_in: ConsoleSignIn,
    pub hammers: Vec<Hammer>,
    /// The built web app; without it only the API is served.
    pub web_dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub enum Mode {
    Tenant(Box<Tenant>),
    Console(Box<Console>),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub listen: SocketAddr,
    pub mode: Mode,
}

/// Reads the variables, trimmed; an empty one counts as absent.
struct Vars<F>(F);

impl<F: Fn(&str) -> Option<String>> Vars<F> {
    fn get(&self, name: &str) -> Option<String> {
        let value = (self.0)(name)?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    }

    fn required(&self, name: &str) -> Result<String> {
        self.get(name)
            .ok_or_else(|| error(format!("{name} is required")))
    }

    fn or(&self, name: &str, default: &str) -> String {
        self.get(name).unwrap_or_else(|| default.to_owned())
    }

    /// Several values, separated by commas or white space.
    fn list(&self, name: &str) -> Vec<String> {
        let value = self.get(name).unwrap_or_default();
        let parts = value.split(|c: char| c == ',' || c.is_whitespace());
        parts
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    }

    fn nets(&self, name: &str) -> Result<Vec<Net>> {
        let parse = |text: String| {
            let net = text.parse::<Net>();
            net.map_err(|why| error(format!("{name}: {why}")))
        };
        self.list(name).into_iter().map(parse).collect()
    }

    fn subscriptions(&self, name: &str) -> Result<Vec<String>> {
        let check = |text: String| {
            let text = text.to_lowercase();
            if is_subscription_id(&text) {
                Ok(text)
            } else {
                Err(error(format!(
                    "{name}: '{text}' is no ID of a subscription"
                )))
            }
        };
        self.list(name).into_iter().map(check).collect()
    }

    /// The address of a service, without a slash at the end.
    fn address(&self, name: &str, default: &str) -> Result<String> {
        let text = self.or(name, default);
        let url = Url::parse(&text).map_err(|_| error(format!("{name} is no address")))?;
        check_transport(name, &url)?;
        Ok(text.trim_end_matches('/').to_owned())
    }

    fn seconds(&self, name: &str, default: Duration) -> Result<Duration> {
        let Some(text) = self.get(name) else {
            return Ok(default);
        };
        match text.parse::<u64>() {
            Ok(seconds @ 1..=3600) => Ok(Duration::from_secs(seconds)),
            _ => Err(error(format!(
                "{name} is a number of seconds between 1 and 3600"
            ))),
        }
    }

    fn is_open(&self) -> Result<bool> {
        match self.get("SIGN_IN").as_deref() {
            None => Ok(false),
            Some("open") => Ok(true),
            Some(_) => Err(error("SIGN_IN is 'open' or absent")),
        }
    }
}

pub fn is_local(url: &Url) -> bool {
    matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Tokens travel to these addresses, so only this machine is reached without encryption.
fn check_transport(name: &str, url: &Url) -> Result<()> {
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_local(url) => Ok(()),
        _ => Err(error(format!(
            "{name} has to start with https://; http:// is for this machine only"
        ))),
    }
}

/// A name of a role, a scope or an ID: something without white space that fits on a line.
fn check_word(name: &str, text: &str) -> Result<()> {
    let is_word = !text.is_empty()
        && text.len() <= MAX_NAME
        && text.chars().all(|c| c.is_ascii_graphic() && c != '"');
    if is_word {
        Ok(())
    } else {
        Err(error(format!(
            "{name} is one word of at most {MAX_NAME} characters"
        )))
    }
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let vars = Vars(lookup);
        let listen: SocketAddr = vars
            .or("LISTEN", DEFAULT_LISTEN)
            .parse()
            .map_err(|_| error("LISTEN is an address and a port, such as 0.0.0.0:8080"))?;
        let is_open = vars.is_open()?;
        if is_open && !listen.ip().is_loopback() {
            return Err(error(
                "SIGN_IN=open is for a server that listens on this machine alone (LISTEN=127.0.0.1:…)",
            ));
        }
        let mode = match vars.required("MODE")?.as_str() {
            "tenant" => Mode::Tenant(Box::new(tenant(&vars, is_open)?)),
            "console" => Mode::Console(Box::new(console(&vars, is_open)?)),
            _ => return Err(error("MODE is 'tenant' or 'console'")),
        };
        Ok(Self { listen, mode })
    }
}

fn tenant<F: Fn(&str) -> Option<String>>(vars: &Vars<F>, is_open: bool) -> Result<Tenant> {
    let alerting = alerting(vars, is_open)?;
    let sign_in = if is_open {
        SignIn::Open
    } else {
        SignIn::Entra(Box::new(entra(vars, alerting.is_some())?))
    };
    let max_bans = match vars.get("MAX_BANS").map(|text| text.parse::<usize>()) {
        None => DEFAULT_MAX_BANS,
        Some(Ok(count @ 1..=MOST_BANS)) => count,
        Some(_) => {
            return Err(error(format!(
                "MAX_BANS is a number between 1 and {MOST_BANS}"
            )));
        }
    };
    let guard = Guard {
        protected: vars.nets("PROTECTED_IPS")?,
        guarded: vars.nets("GUARDED_IPS")?,
        max_bans,
    };
    let list_access = match vars.required("LIST_ACCESS")?.as_str() {
        "open" => ListAccess::Open,
        "token" if is_open => return Err(error("LIST_ACCESS=token needs a sign-in")),
        "token" => {
            let callers = vars.list("LIST_CALLERS");
            if callers.is_empty() {
                return Err(error(
                    "LIST_ACCESS=token needs LIST_CALLERS, the object IDs that may fetch",
                ));
            }
            for caller in &callers {
                check_word("LIST_CALLERS", caller)?;
            }
            ListAccess::Token { callers }
        }
        _ => return Err(error("LIST_ACCESS is 'open' or 'token'")),
    };
    let own_subscription = vars.subscriptions("OWN_SUBSCRIPTION")?;
    let [own_subscription] = <[String; 1]>::try_from(own_subscription).map_err(|_| {
        error("OWN_SUBSCRIPTION is required: the ID of the subscription Hammer runs in")
    })?;
    let limits = Limits {
        own_subscription,
        excluded_subscriptions: vars.subscriptions("EXCLUDED_SUBSCRIPTIONS")?,
    };
    let (place, resources) = places(vars, is_open)?;
    let identity = identity(vars)?;
    if !is_open && identity.is_none() {
        return Err(error(
            "Azure needs a managed identity: AZURE_CLIENT_ID with IDENTITY_ENDPOINT and IDENTITY_HEADER, or with \
             AZURE_FEDERATED_TOKEN_FILE and AZURE_TENANT_ID",
        ));
    }
    let interval = vars.seconds("WORK_INTERVAL", DEFAULT_INTERVAL)?;
    Ok(Tenant {
        sign_in,
        guard,
        list_access,
        limits,
        place,
        resources,
        identity,
        alerting,
        pace: Pace::of(interval),
    })
}

/// Where the state is kept and where the resources are. There are two ways and nothing between them: a Hammer with
/// a sign-in keeps its state in a blob and asks Azure; one without a sign-in is for development and has a file for
/// each. So a slip in `STORE` cannot put the state of a real Hammer on a disk that is gone with the container.
fn places<F: Fn(&str) -> Option<String>>(
    vars: &Vars<F>,
    is_open: bool,
) -> Result<(Place, Resources)> {
    let store = vars.required("STORE")?;
    let arm_file = vars.get("ARM_FILE");
    let is_address = store.starts_with("http://") || store.starts_with("https://");
    if is_open {
        let Some(arm_file) = arm_file.filter(|_| !is_address) else {
            return Err(error(
                "SIGN_IN=open is for development: STORE is the path of a file then, and ARM_FILE names the file that \
                 takes the place of Azure",
            ));
        };
        let resources = Resources::File(PathBuf::from(arm_file));
        return Ok((Place::File(PathBuf::from(store)), resources));
    }
    if arm_file.is_some() {
        return Err(error("ARM_FILE is for development and needs SIGN_IN=open"));
    }
    let url = Url::parse(&store).ok();
    let Some(url) = url.filter(|url| url.scheme() == "https") else {
        return Err(error(
            "STORE is the address of a blob and has to start with https://; a file is for development (SIGN_IN=open)",
        ));
    };
    let azure = vars.address("AZURE_MANAGEMENT_ENDPOINT", arm::ENDPOINT)?;
    Ok((Place::Blob(url), Resources::Azure(azure)))
}

/// Whether and how this Hammer tells people by SMS. `ALERT_SMS` switches it on; half a configuration is a mistake
/// and not a Hammer that silently tells nobody. As with the state there are two ways and nothing between them: a
/// Hammer with a sign-in sends through a provider, one for development writes to a file.
fn alerting<F: Fn(&str) -> Option<String>>(
    vars: &Vars<F>,
    is_open: bool,
) -> Result<Option<Alerting>> {
    let Some(switch) = vars.get(ALERT_SWITCH) else {
        let stray = alert_variables().find(|name| vars.get(name).is_some());
        return match stray {
            None => Ok(None),
            Some(name) => Err(error(format!(
                "{name} is set, but {ALERT_SWITCH} is not: without it this Hammer has no alerts"
            ))),
        };
    };
    let absent =
        |names: &[&str], why: &str| match names.iter().find(|name| vars.get(name).is_some()) {
            None => Ok(()),
            Some(name) => Err(error(format!("{name} {why}"))),
        };
    let provider = match (switch.as_str(), is_open) {
        ("twilio", false) => {
            absent(&["ALERT_SMS_FILE"], "is for development (ALERT_SMS=file)")?;
            absent(&SEVEN_VARIABLES, FOR_SEVEN)?;
            let endpoint = vars.address("TWILIO_ENDPOINT", twilio::ENDPOINT)?;
            let account = twilio::Account {
                endpoint,
                account_sid: vars.required("TWILIO_ACCOUNT_SID")?,
                api_key: vars.required("TWILIO_API_KEY")?,
                api_secret: Secret::new(vars.required("TWILIO_API_SECRET")?),
                sender: vars.required("ALERT_SENDER")?,
            };
            account.check().map_err(error)?;
            Provider::Twilio(account)
        }
        ("seven", false) => {
            absent(&["ALERT_SMS_FILE"], "is for development (ALERT_SMS=file)")?;
            absent(&TWILIO_VARIABLES, FOR_TWILIO)?;
            let account = seven::Account {
                endpoint: vars.address("SEVEN_ENDPOINT", seven::ENDPOINT)?,
                api_key: Secret::new(vars.required("SEVEN_API_KEY")?),
                sender: vars.required("ALERT_SENDER")?,
            };
            account.check().map_err(error)?;
            Provider::Seven(account)
        }
        ("file", true) => {
            absent(&TWILIO_VARIABLES, FOR_TWILIO)?;
            absent(&SEVEN_VARIABLES, FOR_SEVEN)?;
            let for_a_provider =
                "is for a Hammer that sends through a provider (ALERT_SMS=twilio or seven)";
            absent(&["ALERT_SENDER"], for_a_provider)?;
            Provider::File(PathBuf::from(vars.required("ALERT_SMS_FILE")?))
        }
        ("twilio" | "seven", true) => {
            return Err(error(
                "SIGN_IN=open is for development: it sends no SMS, ALERT_SMS is 'file' there",
            ));
        }
        ("file", false) => {
            return Err(error(
                "ALERT_SMS=file is for development and needs SIGN_IN=open",
            ));
        }
        _ => {
            return Err(error(
                "ALERT_SMS is 'twilio' or 'seven', or 'file' for development",
            ));
        }
    };
    let name = vars.required("ALERT_NAME")?;
    let is_name = name.chars().count() <= MAX_ALERT_NAME && !name.chars().any(char::is_control);
    if !is_name {
        return Err(error(format!(
            "ALERT_NAME is what the Hammer is called in an SMS: at most {MAX_ALERT_NAME} characters on one line"
        )));
    }
    let language = match vars.or("ALERT_LANGUAGE", "en").as_str() {
        "en" => Language::English,
        "de" => Language::German,
        _ => return Err(error("ALERT_LANGUAGE is 'en' or 'de'")),
    };
    let max_per_hour = match vars
        .get("ALERT_MAX_PER_HOUR")
        .map(|text| text.parse::<usize>())
    {
        None => DEFAULT_NOTICES_PER_HOUR,
        Some(Ok(count @ 1..=MOST_PER_HOUR)) => count,
        Some(_) => {
            return Err(error(format!(
                "ALERT_MAX_PER_HOUR is a number between 1 and {MOST_PER_HOUR}"
            )));
        }
    };
    Ok(Some(Alerting {
        provider,
        wording: Wording { name, language },
        rules: Rules { max_per_hour },
    }))
}

impl Pace {
    pub const fn of(interval: Duration) -> Self {
        Self {
            interval,
            idle: Duration::from_secs(60),
            repeat: Duration::from_secs(60),
            stuck: Duration::from_secs(30 * 60),
            failing: Duration::from_secs(5 * 60),
            patience: Patience {
                rest: Duration::from_secs(30 * 60),
                others: Duration::from_secs(30 * 60),
                settle: Duration::from_secs(3 * 60),
                insist: Duration::from_secs(30 * 60),
            },
            sending: Sending {
                claim: Duration::from_secs(2 * 60),
                retry: Duration::from_secs(15),
                attempts: 6,
                ask_for: Duration::from_secs(30 * 60),
                takes: Duration::from_secs(15),
                fresh: Duration::from_secs(60 * 60),
            },
        }
    }
}

fn entra<F: Fn(&str) -> Option<String>>(vars: &Vars<F>, has_alerts: bool) -> Result<Entra> {
    let word = |name: &str, default: &str| {
        let text = vars.or(name, default);
        check_word(name, &text).map(|()| text)
    };
    let required = |name: &str| {
        let text = vars.required(name)?;
        check_word(name, &text).map(|()| text)
    };
    let application_names = match vars.get("APPLICATION_NAMES") {
        None => BTreeMap::new(),
        Some(text) => serde_json::from_str::<BTreeMap<String, String>>(&text)
            .map_err(|_| error("APPLICATION_NAMES is a JSON object of object IDs and names"))?,
    };
    let is_name = |name: &String| !name.trim().is_empty() && name.chars().count() <= MAX_NAME;
    if !application_names.values().all(is_name) {
        return Err(error(format!(
            "APPLICATION_NAMES: a name has between 1 and {MAX_NAME} characters"
        )));
    }
    let allowed_clients = vars.list("ALLOWED_CLIENTS");
    for client in &allowed_clients {
        check_word("ALLOWED_CLIENTS", client)?;
    }
    let alert_role = |name: &str, default: &str| {
        if has_alerts {
            word(name, default).map(Some)
        } else {
            Ok(None)
        }
    };
    let entra = Entra {
        authority: vars.address("ENTRA_AUTHORITY", AUTHORITY)?,
        tenant_id: required("ENTRA_TENANT_ID")?,
        audience: required("ENTRA_AUDIENCE")?,
        scope: word("ENTRA_SCOPE", DEFAULT_SCOPE)?,
        role_ban: word("ROLE_BAN", DEFAULT_ROLE_BAN)?,
        role_stop: word("ROLE_STOP", DEFAULT_ROLE_STOP)?,
        role_alert: alert_role("ROLE_ALERT", DEFAULT_ROLE_ALERT)?,
        role_recipients: alert_role("ROLE_RECIPIENTS", DEFAULT_ROLE_RECIPIENTS)?,
        application_names,
        allowed_clients,
    };
    let roles = [Some(&entra.role_ban), Some(&entra.role_stop)];
    let roles = roles
        .into_iter()
        .chain([entra.role_alert.as_ref(), entra.role_recipients.as_ref()]);
    let roles: Vec<&String> = roles.flatten().collect();
    let is_twice = |(place, role): (usize, &&String)| roles[..place].contains(role);
    if roles.iter().enumerate().any(is_twice) {
        return Err(error(if has_alerts {
            "ROLE_BAN, ROLE_STOP, ROLE_ALERT and ROLE_RECIPIENTS are four roles: no two have the same name"
        } else {
            "ROLE_BAN and ROLE_STOP are two roles"
        }));
    }
    Ok(entra)
}

fn identity<F: Fn(&str) -> Option<String>>(vars: &Vars<F>) -> Result<Option<Identity>> {
    let endpoint = vars.get("IDENTITY_ENDPOINT");
    let token_file = vars.get("AZURE_FEDERATED_TOKEN_FILE");
    if endpoint.is_none() && token_file.is_none() {
        return Ok(None);
    }
    let client_id = vars.required("AZURE_CLIENT_ID")?;
    if let Some(token_file) = token_file {
        return Ok(Some(Identity::Workload {
            token_file: PathBuf::from(token_file),
            authority: vars.address("AZURE_AUTHORITY_HOST", AUTHORITY)?,
            tenant_id: vars.required("AZURE_TENANT_ID")?,
            client_id,
        }));
    }
    Ok(Some(Identity::Managed {
        endpoint: endpoint.unwrap_or_default(),
        header: vars.required("IDENTITY_HEADER")?,
        client_id,
    }))
}

fn console<F: Fn(&str) -> Option<String>>(vars: &Vars<F>, is_open: bool) -> Result<Console> {
    let sign_in = if is_open {
        ConsoleSignIn::Open
    } else {
        let required = |name: &str| {
            let text = vars.required(name)?;
            check_word(name, &text).map(|()| text)
        };
        ConsoleSignIn::Entra {
            authority: vars.address("ENTRA_AUTHORITY", AUTHORITY)?,
            tenant_id: required("ENTRA_TENANT_ID")?,
            client_id: required("ENTRA_CLIENT_ID")?,
        }
    };
    let hammers: Vec<Hammer> =
        serde_json::from_str(&vars.required("HAMMERS")?).map_err(|cause| {
            error(format!(
                "HAMMERS is a JSON list of objects with name, label, url and scope: {cause}"
            ))
        })?;
    if hammers.is_empty() || hammers.len() > MAX_HAMMERS {
        return Err(error(format!(
            "HAMMERS names between 1 and {MAX_HAMMERS} Hammers"
        )));
    }
    for (place, hammer) in hammers.iter().enumerate() {
        let name = &hammer.name;
        let is_plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if name.is_empty() || name.len() > 32 || !name.chars().all(is_plain) {
            return Err(error(format!(
                "HAMMERS: the name '{name}' has to be 1 to 32 lower-case letters, digits and hyphens"
            )));
        }
        if hammers[..place].iter().any(|other| other.name == *name) {
            return Err(error(format!("HAMMERS: the name '{name}' is there twice")));
        }
        let label = hammer.label.trim();
        if label.is_empty() || label.chars().count() > MAX_NAME {
            return Err(error(format!(
                "HAMMERS: '{name}' needs a label of at most {MAX_NAME} characters"
            )));
        }
        check_transport(&format!("HAMMERS: the url of '{name}'"), &hammer.url)?;
        if !is_open {
            check_word(&format!("HAMMERS: the scope of '{name}'"), &hammer.scope)?;
        }
    }
    Ok(Console {
        sign_in,
        hammers,
        web_dir: vars.get("WEB_DIR").map(PathBuf::from),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUBSCRIPTION: &str = "00000000-0000-0000-0000-000000000001";

    fn read(vars: &[(&str, &str)]) -> Result<Config> {
        Config::from_lookup(|name| {
            let found = vars.iter().find(|(known, _)| *known == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    }

    fn read_tenant(vars: &[(&str, &str)]) -> Result<Tenant> {
        match read(vars)?.mode {
            Mode::Tenant(tenant) => Ok(*tenant),
            Mode::Console(_) => Err(error("a console")),
        }
    }

    fn read_console(vars: &[(&str, &str)]) -> Result<Console> {
        match read(vars)?.mode {
            Mode::Console(console) => Ok(*console),
            Mode::Tenant(_) => Err(error("a tenant")),
        }
    }

    /// A Hammer as it runs in a container app.
    fn tenant_vars() -> Vec<(&'static str, &'static str)> {
        vec![
            ("MODE", "tenant"),
            ("ENTRA_TENANT_ID", "00000000-0000-0000-0000-0000000000aa"),
            ("ENTRA_AUDIENCE", "00000000-0000-0000-0000-0000000000bb"),
            ("LIST_ACCESS", "open"),
            ("OWN_SUBSCRIPTION", SUBSCRIPTION),
            ("STORE", "https://store.example.com/hammer/state.json"),
            ("AZURE_CLIENT_ID", "00000000-0000-0000-0000-0000000000cc"),
            ("IDENTITY_ENDPOINT", "http://localhost:42356/msi/token"),
            ("IDENTITY_HEADER", "header"),
        ]
    }

    fn with<'a>(
        mut vars: Vec<(&'a str, &'a str)>,
        changed: &[(&'a str, &'a str)],
    ) -> Vec<(&'a str, &'a str)> {
        for (name, value) in changed {
            vars.retain(|(known, _)| known != name);
            vars.push((name, value));
        }
        vars
    }

    fn message(result: Result<impl std::fmt::Debug>) -> String {
        result.expect_err("it is refused").to_string()
    }

    #[test]
    fn a_tenant_needs_little() {
        let tenant = read_tenant(&tenant_vars()).expect("a configuration");
        let SignIn::Entra(entra) = &tenant.sign_in else {
            panic!("people sign in");
        };
        assert_eq!(entra.authority, AUTHORITY);
        assert_eq!(
            (entra.role_ban.as_str(), entra.role_stop.as_str()),
            ("Hammer.Ban", "Hammer.Stop")
        );
        assert_eq!(entra.scope, "access");
        assert_eq!(tenant.guard.max_bans, 9_500);
        assert!(tenant.guard.protected.is_empty() && tenant.guard.guarded.is_empty());
        assert_eq!(tenant.list_access, ListAccess::Open);
        assert_eq!(tenant.limits.own_subscription, SUBSCRIPTION);
        assert!(matches!(tenant.place, Place::Blob(_)));
        assert_eq!(tenant.resources, Resources::Azure(arm::ENDPOINT.to_owned()));
        assert!(matches!(tenant.identity, Some(Identity::Managed { .. })));
        assert_eq!(tenant.pace.interval, Duration::from_secs(15));
    }

    #[test]
    fn everything_of_an_operator_is_configuration() {
        let vars = with(
            tenant_vars(),
            &[
                ("ROLE_BAN", "Ban.Write"),
                ("ROLE_STOP", "Stop.Write"),
                (
                    "APPLICATION_NAMES",
                    r#"{"00000000-0000-0000-0000-0000000000dd": "Orchestrator"}"#,
                ),
                (
                    "PROTECTED_IPS",
                    "198.18.0.0/24, 198.18.1.1, 2001:2:0:a00::/56",
                ),
                ("GUARDED_IPS", "198.18.2.0/24 2001:2::7"),
                ("MAX_BANS", "100"),
                ("LIST_ACCESS", "token"),
                ("LIST_CALLERS", "00000000-0000-0000-0000-0000000000ee"),
                (
                    "ALLOWED_CLIENTS",
                    "00000000-0000-0000-0000-0000000000c1, 00000000-0000-0000-0000-0000000000c2",
                ),
                (
                    "EXCLUDED_SUBSCRIPTIONS",
                    "00000000-0000-0000-0000-00000000000A 00000000-0000-0000-0000-00000000000b",
                ),
                ("WORK_INTERVAL", "5"),
            ],
        );
        let tenant = read_tenant(&vars).expect("a configuration");
        let SignIn::Entra(entra) = &tenant.sign_in else {
            panic!("people sign in");
        };
        assert_eq!(entra.role_ban, "Ban.Write");
        assert_eq!(entra.application_names.len(), 1);
        assert_eq!(entra.allowed_clients.len(), 2);
        assert_eq!(
            (tenant.guard.protected.len(), tenant.guard.guarded.len()),
            (3, 2)
        );
        assert_eq!(tenant.guard.max_bans, 100);
        assert!(matches!(tenant.list_access, ListAccess::Token { callers } if callers.len() == 1));
        assert_eq!(
            tenant.limits.excluded_subscriptions,
            [
                "00000000-0000-0000-0000-00000000000a",
                "00000000-0000-0000-0000-00000000000b"
            ]
        );
        assert_eq!(tenant.pace.interval, Duration::from_secs(5));
    }

    #[test]
    fn a_pod_in_a_cluster_uses_its_service_account() {
        let mut vars = with(
            tenant_vars(),
            &[
                (
                    "AZURE_FEDERATED_TOKEN_FILE",
                    "/var/run/secrets/azure/tokens/azure-identity-token",
                ),
                ("AZURE_TENANT_ID", "00000000-0000-0000-0000-0000000000aa"),
                ("AZURE_AUTHORITY_HOST", "https://login.microsoftonline.com/"),
            ],
        );
        vars.retain(|(name, _)| !name.starts_with("IDENTITY_"));
        let tenant = read_tenant(&vars).expect("a configuration");
        let Some(Identity::Workload { authority, .. }) = tenant.identity else {
            panic!("a workload identity");
        };
        assert_eq!(authority, AUTHORITY);
    }

    #[test]
    fn what_is_wrong_is_said_at_the_start() {
        let refused: [(&[(&str, &str)], &str); 20] = [
            (&[("MODE", "both")], "MODE is"),
            (&[("ENTRA_AUDIENCE", "")], "ENTRA_AUDIENCE is required"),
            (&[("ENTRA_AUTHORITY", "http://example.com")], "https://"),
            (&[("ROLE_STOP", "Hammer.Ban")], "two roles"),
            (&[("PROTECTED_IPS", "198.18.0.0/33")], "PROTECTED_IPS"),
            (&[("GUARDED_IPS", "example.com")], "GUARDED_IPS"),
            (&[("GUARDED_IPS", "2001:2::/129")], "GUARDED_IPS"),
            (
                &[("GUARDED_IPS", "198.18.0.0/+24")],
                "is no address or range",
            ),
            (
                &[("PROTECTED_IPS", "198.18.0.0/24 ::ffff:198.18.1.0/120")],
                "PROTECTED_IPS: '::ffff:198.18.1.0/120' is a range of IPv4 addresses written as IPv6",
            ),
            (&[("MAX_BANS", "0")], "MAX_BANS"),
            (&[("LIST_ACCESS", "")], "LIST_ACCESS is required"),
            (&[("LIST_ACCESS", "token")], "LIST_CALLERS"),
            (&[("OWN_SUBSCRIPTION", "")], "OWN_SUBSCRIPTION"),
            (
                &[("EXCLUDED_SUBSCRIPTIONS", "all")],
                "EXCLUDED_SUBSCRIPTIONS",
            ),
            (&[("STORE", "http://example.com/state.json")], "https://"),
            (&[("STORE", "http://127.0.0.1:1/state.json")], "https://"),
            (&[("STORE", "state.json")], "https://"),
            (&[("ARM_FILE", "resources.json")], "needs SIGN_IN=open"),
            (&[("IDENTITY_HEADER", "")], "IDENTITY_HEADER"),
            (&[("IDENTITY_ENDPOINT", "")], "managed identity"),
        ];
        for (changed, expected) in refused {
            let text = message(read(&with(tenant_vars(), changed)));
            assert!(text.contains(expected), "{changed:?}: {text}");
        }
        assert!(message(read(&[])).contains("MODE is required"));
    }

    const ACCOUNT_SID: &str = "AC00000000000000000000000000000000";
    const API_KEY: &str = "SK00000000000000000000000000000000";

    /// What a Hammer needs in addition to tell people by SMS.
    fn alert_vars() -> Vec<(&'static str, &'static str)> {
        let alerts = [
            ("ALERT_SMS", "twilio"),
            ("ALERT_NAME", "North"),
            ("ALERT_SENDER", "Hammer"),
            ("TWILIO_ACCOUNT_SID", ACCOUNT_SID),
            ("TWILIO_API_KEY", API_KEY),
            ("TWILIO_API_SECRET", "hidden-word"),
        ];
        with(tenant_vars(), &alerts)
    }

    #[test]
    fn a_hammer_tells_nobody_unless_it_is_set_up_to() {
        let tenant = read_tenant(&tenant_vars()).expect("a configuration");
        assert_eq!(tenant.alerting, None);
        let SignIn::Entra(entra) = &tenant.sign_in else {
            panic!("people sign in");
        };
        assert_eq!((&entra.role_alert, &entra.role_recipients), (&None, &None));
        // what means something only with alerts is a mistake without them, not a Hammer that silently tells nobody
        for stray in alert_variables() {
            let said = message(read(&with(tenant_vars(), &[(stray, "x")])));
            assert!(
                said.starts_with(stray) && said.contains("ALERT_SMS is not"),
                "{said}"
            );
        }
    }

    #[test]
    fn alerts_need_a_provider_and_a_name() {
        let tenant = read_tenant(&alert_vars()).expect("a configuration");
        let alerting = tenant.alerting.expect("alerts");
        let Provider::Twilio(account) = &alerting.provider else {
            panic!("Twilio");
        };
        assert_eq!(account.endpoint, twilio::ENDPOINT);
        assert_eq!(
            (account.sender.as_str(), account.api_key.as_str()),
            ("Hammer", API_KEY)
        );
        assert_eq!(alerting.wording.name, "North");
        assert_eq!(alerting.wording.language, Language::English);
        assert_eq!(alerting.rules.max_per_hour, 20);
        let SignIn::Entra(entra) = &tenant.sign_in else {
            panic!("people sign in");
        };
        assert_eq!(entra.role_alert.as_deref(), Some("Hammer.Alert"));
        assert_eq!(entra.role_recipients.as_deref(), Some("Hammer.Recipients"));
        // nothing prints the secret
        assert!(!format!("{alerting:?}").contains("hidden-word"));

        let changed = with(
            alert_vars(),
            &[
                ("TWILIO_ENDPOINT", "https://api.dublin.ie1.twilio.com/"),
                ("ALERT_LANGUAGE", "de"),
                ("ALERT_MAX_PER_HOUR", "5"),
                ("ALERT_SENDER", "+447700900000"),
                ("ROLE_ALERT", "Alert.Write"),
            ],
        );
        let alerting = read_tenant(&changed).expect("a configuration").alerting;
        let alerting = alerting.expect("alerts");
        let Provider::Twilio(account) = &alerting.provider else {
            panic!("Twilio");
        };
        assert_eq!(account.endpoint, "https://api.dublin.ie1.twilio.com");
        assert_eq!(alerting.wording.language, Language::German);
        assert_eq!(alerting.rules.max_per_hour, 5);

        // half a configuration is said at the start
        let refused: [(&[(&str, &str)], &str); 17] = [
            (&[("ALERT_SMS", "sms")], "ALERT_SMS is 'twilio'"),
            (&[("ALERT_SMS", "file")], "needs SIGN_IN=open"),
            (&[("ALERT_NAME", "")], "ALERT_NAME is required"),
            (
                &[("ALERT_NAME", "A Hammer with a name much too long")],
                "ALERT_NAME",
            ),
            (&[("ALERT_SENDER", "")], "ALERT_SENDER is required"),
            (&[("ALERT_SENDER", "Somebody else")], "ALERT_SENDER"),
            (
                &[("TWILIO_ACCOUNT_SID", "")],
                "TWILIO_ACCOUNT_SID is required",
            ),
            (
                &[("TWILIO_ACCOUNT_SID", API_KEY)],
                "TWILIO_ACCOUNT_SID is 'AC'",
            ),
            (&[("TWILIO_API_KEY", "")], "TWILIO_API_KEY is required"),
            (
                &[("TWILIO_API_KEY", ACCOUNT_SID)],
                "TWILIO_API_KEY is the SID",
            ),
            (
                &[("TWILIO_API_SECRET", "")],
                "TWILIO_API_SECRET is required",
            ),
            (&[("TWILIO_ENDPOINT", "http://example.com")], "https://"),
            (
                &[("SEVEN_API_KEY", "hidden-key")],
                "SEVEN_API_KEY is for a Hammer that sends through seven",
            ),
            (
                &[("ALERT_SMS_FILE", "sms.jsonl")],
                "ALERT_SMS_FILE is for development",
            ),
            (&[("ALERT_LANGUAGE", "fr")], "ALERT_LANGUAGE is"),
            (&[("ALERT_MAX_PER_HOUR", "0")], "ALERT_MAX_PER_HOUR"),
            (&[("ROLE_RECIPIENTS", "Hammer.Stop")], "four roles"),
        ];
        for (changed, expected) in refused {
            let text = message(read(&with(alert_vars(), changed)));
            assert!(text.contains(expected), "{changed:?}: {text}");
            assert!(!text.contains("hidden-word"), "{text}");
        }
    }

    #[test]
    fn a_hammer_sends_through_one_provider_of_two() {
        let mut vars = alert_vars();
        vars.retain(|(name, _)| !name.starts_with("TWILIO_"));
        let vars = with(
            vars,
            &[("ALERT_SMS", "seven"), ("SEVEN_API_KEY", "hidden-key")],
        );
        let alerting = read_tenant(&vars).expect("a configuration").alerting;
        let alerting = alerting.expect("alerts");
        assert_eq!(alerting.provider.name(), "seven");
        let Provider::Seven(account) = &alerting.provider else {
            panic!("seven");
        };
        assert_eq!(account.endpoint, seven::ENDPOINT);
        assert_eq!(account.sender, "Hammer");
        // nothing prints the key
        assert!(!format!("{alerting:?}").contains("hidden-key"));

        let elsewhere = with(vars.clone(), &[("SEVEN_ENDPOINT", "https://example.com/")]);
        let alerting = read_tenant(&elsewhere).expect("a configuration").alerting;
        let Some(Provider::Seven(account)) = alerting.map(|alerting| alerting.provider) else {
            panic!("seven");
        };
        assert_eq!(account.endpoint, "https://example.com");

        let refused: [(&[(&str, &str)], &str); 7] = [
            (&[("SEVEN_API_KEY", "")], "SEVEN_API_KEY is required"),
            (
                &[("SEVEN_API_KEY", "two words")],
                "SEVEN_API_KEY is the API key",
            ),
            (&[("SEVEN_ENDPOINT", "http://example.com")], "https://"),
            (&[("ALERT_SENDER", "")], "ALERT_SENDER is required"),
            // a name with a space arrives through Twilio, not through seven
            (
                &[("ALERT_SENDER", "Hammer One")],
                "ALERT_SENDER is a number",
            ),
            (
                &[("TWILIO_API_KEY", API_KEY)],
                "TWILIO_API_KEY is for a Hammer that sends through Twilio",
            ),
            (
                &[("ALERT_SMS_FILE", "sms.jsonl")],
                "ALERT_SMS_FILE is for development",
            ),
        ];
        for (changed, expected) in refused {
            let text = message(read(&with(vars.clone(), changed)));
            assert!(text.contains(expected), "{changed:?}: {text}");
            assert!(!text.contains("hidden-key"), "{text}");
        }
    }

    #[test]
    fn a_hammer_for_development_writes_its_sms_to_a_file() {
        let vars = [
            ("MODE", "tenant"),
            ("SIGN_IN", "open"),
            ("LISTEN", "127.0.0.1:8080"),
            ("LIST_ACCESS", "open"),
            ("OWN_SUBSCRIPTION", SUBSCRIPTION),
            ("STORE", "state.json"),
            ("ARM_FILE", "resources.json"),
            ("ALERT_SMS", "file"),
            ("ALERT_SMS_FILE", "sms.jsonl"),
            ("ALERT_NAME", "Development"),
        ];
        let alerting = read_tenant(&vars).expect("a configuration").alerting;
        let alerting = alerting.expect("alerts");
        assert_eq!(alerting.provider, Provider::File("sms.jsonl".into()));
        // it never sends anything real
        for provider in ["twilio", "seven"] {
            let real = with(vars.to_vec(), &[("ALERT_SMS", provider)]);
            assert!(message(read(&real)).contains("it sends no SMS"));
        }
        let with_seven = with(vars.to_vec(), &[("SEVEN_API_KEY", "hidden-key")]);
        assert!(message(read(&with_seven)).contains("SEVEN_API_KEY is for a Hammer that sends"));
        let with_key = with(vars.to_vec(), &[("TWILIO_API_KEY", API_KEY)]);
        assert!(message(read(&with_key)).contains("TWILIO_API_KEY is for a Hammer that sends"));
        let with_sender = with(vars.to_vec(), &[("ALERT_SENDER", "Hammer")]);
        assert!(message(read(&with_sender)).contains("ALERT_SENDER is for a Hammer that sends"));
        let mut no_file = vars.to_vec();
        no_file.retain(|(name, _)| *name != "ALERT_SMS_FILE");
        assert!(message(read(&no_file)).contains("ALERT_SMS_FILE is required"));
    }

    #[test]
    fn an_open_server_listens_on_this_machine_alone() {
        let vars = [
            ("MODE", "tenant"),
            ("SIGN_IN", "open"),
            ("LISTEN", "127.0.0.1:8080"),
            ("LIST_ACCESS", "open"),
            ("OWN_SUBSCRIPTION", SUBSCRIPTION),
            ("STORE", "state.json"),
            ("ARM_FILE", "resources.json"),
        ];
        let tenant = read_tenant(&vars).expect("a configuration");
        assert_eq!(tenant.sign_in, SignIn::Open);
        assert_eq!(tenant.place, Place::File("state.json".into()));
        assert_eq!(tenant.resources, Resources::File("resources.json".into()));
        assert_eq!(tenant.identity, None);
        let elsewhere = with(vars.to_vec(), &[("LISTEN", "0.0.0.0:8080")]);
        assert!(message(read(&elsewhere)).contains("this machine alone"));
        let with_token = with(vars.to_vec(), &[("LIST_ACCESS", "token")]);
        assert!(message(read(&with_token)).contains("needs a sign-in"));
        // nothing of a real Hammer goes together with it
        let with_blob = with(
            vars.to_vec(),
            &[("STORE", "https://example.com/state.json")],
        );
        assert!(message(read(&with_blob)).contains("for development"));
        let mut with_azure = vars.to_vec();
        with_azure.retain(|(name, _)| *name != "ARM_FILE");
        assert!(message(read(&with_azure)).contains("for development"));
    }

    const HAMMERS: &str = r#"[
        {"name": "one", "label": "Tenant one", "url": "https://one.example.com/mcp", "scope": "api://one/access"},
        {"name": "two", "label": "Tenant two", "url": "https://two.example.com/mcp", "scope": "api://two/access"}
    ]"#;

    fn console_vars() -> Vec<(&'static str, &'static str)> {
        vec![
            ("MODE", "console"),
            ("ENTRA_TENANT_ID", "00000000-0000-0000-0000-0000000000aa"),
            ("ENTRA_CLIENT_ID", "00000000-0000-0000-0000-0000000000ff"),
            ("HAMMERS", HAMMERS),
        ]
    }

    #[test]
    fn a_console_knows_its_hammers() {
        let console = read_console(&console_vars()).expect("a configuration");
        assert!(matches!(console.sign_in, ConsoleSignIn::Entra { .. }));
        let names: Vec<&str> = console
            .hammers
            .iter()
            .map(|hammer| hammer.name.as_str())
            .collect();
        assert_eq!(names, ["one", "two"]);
        assert_eq!(console.web_dir, None);

        let hammers = |text: &'static str| with(console_vars(), &[("HAMMERS", text)]);
        let refused = [
            ("[]", "between 1 and"),
            ("{}", "JSON list"),
            (
                r#"[{"name": "One", "label": "x", "url": "https://example.com/mcp", "scope": "s"}]"#,
                "lower-case",
            ),
            (
                r#"[{"name": "one", "label": " ", "url": "https://example.com/mcp", "scope": "s"}]"#,
                "label",
            ),
            (
                r#"[{"name": "one", "label": "x", "url": "http://example.com/mcp", "scope": "s"}]"#,
                "https://",
            ),
            (
                r#"[{"name": "one", "label": "x", "url": "https://example.com/mcp"}]"#,
                "scope",
            ),
            (
                r#"[{"name": "one", "label": "x", "url": "https://example.com/mcp", "scope": "s"},
                    {"name": "one", "label": "y", "url": "https://example.com/mcp", "scope": "s"}]"#,
                "twice",
            ),
        ];
        for (text, expected) in refused {
            let said = message(read(&hammers(text)));
            assert!(said.contains(expected), "{text}: {said}");
        }
        let no_client = with(console_vars(), &[("ENTRA_CLIENT_ID", "")]);
        assert!(message(read(&no_client)).contains("ENTRA_CLIENT_ID is required"));
    }
}
