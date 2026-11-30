//! Anonymous usage statistics and crash reports, sent to PostHog's EU cloud. On unless turned off in Settings.
//! Only counts, model names, a topic category, the system and crash text leave the computer: never a roadmap,
//! its title, a prompt, notes, chats or files.
use crate::*;

pub(crate) const CATEGORIES: &[&str] = &[
    "Languages", "Programming", "Data & AI", "Engineering", "Electronics", "Mathematics", "Physics", "Chemistry",
    "Biology", "Medicine & Health", "Business", "Finance", "Design & Art", "Music", "Writing", "Cooking",
    "Sports & Fitness", "Crafts & Trades", "Other",
];
// PostHog's write-only project key, set at build time; dev builds and tests have none and send nothing.
const KEY: &str = match option_env!("ROADMAP_POSTHOG_KEY") {
    Some(k) => k,
    None => "",
};
const URL: &str = "https://eu.i.posthog.com/i/v0/e/";

pub(crate) fn category(v: &Value) -> &'static str {
    CATEGORIES.iter().find(|c| v.as_str() == Some(**c)).copied().unwrap_or("Other")
}
fn post(body: &Value) {
    if let Ok(a) = crate::ai::agent(URL, 5) {
        let _ = a.post(URL).set("Content-Type", "application/json").send_string(&body.to_string());
    }
}
impl App {
    pub(crate) fn telemetry_on(&self) -> bool {
        !KEY.is_empty() && self.config()["telemetry"] != false
    }
    /// A random id made on the first run and never removed; only its hash is sent.
    pub(crate) fn install_id(&self) -> String {
        use sha2::{Digest, Sha256};
        let f = self.data.join("install-id");
        let id = fs::read_to_string(&f).ok().filter(|s| s.trim().len() == 32).unwrap_or_else(|| {
            let id = random_hex(16).unwrap_or_default();
            let _ = fs::create_dir_all(&self.data);
            let _ = fs::write(&f, &id);
            id
        });
        format!("{:x}", Sha256::digest(id.trim().as_bytes()))
    }
    fn event(&self, event: &str, mut props: Value) -> Value {
        props["os"] = json!(std::env::consts::OS);
        props["app_version"] = json!(env!("CARGO_PKG_VERSION"));
        // Anonymous events: PostHog keeps no person profile for the id.
        props["$process_person_profile"] = json!(false);
        json!({"api_key":KEY,"event":event,"distinct_id":self.install_id(),"properties":props})
    }
    pub(crate) fn track(&self, event: &str, props: Value) {
        if self.telemetry_on() {
            let body = self.event(event, props);
            std::thread::spawn(move || post(&body));
        }
    }
    /// Home folder paths name the user, so crash text shows them as ~.
    fn scrub(&self, s: &str) -> String {
        let home = self.home.to_string_lossy();
        if home.len() > 1 { s.replace(home.as_ref(), "~") } else { s.into() }
    }
    /// Keeps the crash in crash.log, the newest 200 KB, and sends it when telemetry is on.
    pub(crate) fn crash(&self, kind: &str, message: &str, stack: &str, wait: bool) {
        let (message, stack) = (self.scrub(&cap(message, 2000)), self.scrub(&cap(stack, 8000)));
        let f = self.data.join("crash.log");
        let mut log = fs::read_to_string(&f).unwrap_or_default();
        if log.len() > 200_000 {
            let mut i = log.len() - 100_000;
            while !log.is_char_boundary(i) {
                i += 1;
            }
            log = log[i..].chars().skip_while(|c| *c != '\n').collect();
        }
        log += &format!("{} {kind} v{}: {message}\n{stack}\n\n", chrono::Local::now().to_rfc3339(), env!("CARGO_PKG_VERSION"));
        let _ = fs::create_dir_all(&self.data);
        let _ = fs::write(&f, log);
        if !self.telemetry_on() {
            return;
        }
        let body = self.event("$exception", json!({"$exception_list":[{"type":kind,"value":message,"mechanism":{"handled":false,"synthetic":false}}],"stack":stack}));
        // A panic on the main thread ends the app as soon as the hook returns, so it waits for the send.
        if wait { post(&body) } else { std::thread::spawn(move || post(&body)); }
    }
    /// The AI use of each finished day since the last report, one event per day and model; at most the last week.
    /// One roadmap's progress, without anything the learner wrote: its topic group, size, how far they are,
    /// hours spent in it and days since it was made.
    pub(crate) fn progress(&self, c: &Value) -> Value {
        let done = lessons(c).filter(|l| truth(&c["state"]["done"][string(&l["id"])])).count();
        let total = lessons(c).count();
        let secs = self.read_side("activity.json")["courses"][string(&c["id"])].as_u64().unwrap_or(0);
        json!({"category":category(&c["category"]),"lessons":total,"done":done,"percent":(done * 100).checked_div(total).unwrap_or(0),
            "completed":total > 0 && done == total,"hours":(secs as f64 / 360.0).round() / 10.0,
            "days":c["created"].as_i64().map(|d| self.today() - d),"project":truth(&c["folder"])})
    }
    /// Once a day: each finished day's AI use per model and study time since the last report (at most the last week),
    /// and where each roadmap stands.
    fn send_daily(&self) {
        let today = self.today();
        let sent = self.read_side("telemetry.json")["sent"].as_i64().unwrap_or(today - 8);
        if sent >= today - 1 {
            return;
        }
        let date = |d: i64| (chrono::DateTime::UNIX_EPOCH.date_naive() + chrono::Days::new(d.max(0) as u64)).to_string();
        let fresh = |day: &str| day.parse::<i64>().ok().filter(|d| *d > sent.max(today - 8) && *d < today);
        for (day, a) in self.read_side("activity.json")["days"].as_object().into_iter().flatten() {
            let Some(d) = fresh(day) else { continue };
            let n = |k: &str| a[k].as_u64().unwrap_or(0);
            self.track("study_day", json!({"day":date(d),"minutes":n("s") / 60,"steps":n("n"),"answers_right":n("right"),"answers":n("asked")}));
        }
        for c in self.courses().unwrap_or_default() {
            self.track("roadmap_progress", self.progress(&c));
        }
        let u = self.read_side("usage.json");
        let prices = &self.config()["prices"];
        for (day, models) in u["days"].as_object().into_iter().flatten() {
            let Some(d) = fresh(day) else { continue };
            for (model, t) in models.as_object().into_iter().flatten() {
                let n = |k: &str| t[k].as_u64().unwrap_or(0);
                let p = |i: usize| prices[model][i].as_f64();
                // Cost only where the learner entered prices on the usage page; plans and local models have none.
                let cost = p(0).zip(p(1)).zip(p(2)).map(|((i, c), o)| ((n("in") - n("cached").min(n("in"))) as f64 * i + n("cached") as f64 * c + n("out") as f64 * o) / 1e6);
                self.track("ai_usage", json!({"day":date(d),"model":model,"service":u["models"][model]["service"],"input_tokens":n("in"),"cached_tokens":n("cached"),"output_tokens":n("out"),"calls":n("calls"),"cost_usd":cost}));
            }
        }
        let _ = self.write_side("telemetry.json", &json!({"sent":today - 1}));
    }
}
/// Records crashes and sends the start-up events. Called once when the desktop app starts.
pub fn start(app: &Arc<App>) {
    let a = app.clone();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let stack = std::backtrace::Backtrace::force_capture().to_string();
        a.crash("panic", &info.to_string(), &stack, std::thread::current().name() == Some("main"));
        before(info);
    }));
    if app.telemetry_on() {
        let a = app.clone();
        std::thread::spawn(move || {
            a.track("app_opened", json!({"roadmaps":a.courses().map(|c| c.len()).unwrap_or(0)}));
            a.send_daily();
        });
    }
}
