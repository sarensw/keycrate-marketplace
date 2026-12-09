// KeyCrate extension: Philips Hue. A key switches a room, zone or light, or recalls a scene.
// It reaches the bridge through KeyCrate's "http" request, with Hue's local API. Protocol: `keycrate guide`.
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Lines, StdinLock, Write};

/// The bridge's address and the key it gave us when its button was pressed. /data is this extension's own folder.
const SAVED: &str = "/data/bridge.json";

/// One line per message, flushed: KeyCrate reads lines, and a buffered one arrives late.
fn send(message: Value) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{message}");
    let _ = out.flush();
}

/// Events from stdin. While we wait for answers to our requests, other events wait in a queue.
struct Events {
    stdin: Lines<StdinLock<'static>>,
    waiting: VecDeque<Value>,
    next_id: u64,
}

impl Events {
    fn next(&mut self) -> Option<Value> {
        self.waiting.pop_front().or_else(|| self.read())
    }

    fn read(&mut self) -> Option<Value> {
        loop {
            let line = self.stdin.next()?.ok()?; // EOF: the deck closed and our work is done
            if let Ok(event) = serde_json::from_str(&line) {
                return Some(event);
            }
        }
    }

    /// Sends HTTP requests together and returns their answers in the same order: each response body as JSON, or None
    /// when there was none (nobody at that address, a timeout).
    fn http(&mut self, requests: Vec<Value>) -> Vec<Option<Value>> {
        let mut ids = Vec::new();
        for mut request in requests {
            self.next_id += 1;
            request["id"] = json!(self.next_id.to_string());
            request["request"] = json!("http");
            ids.push(self.next_id.to_string());
            send(request);
        }
        let mut answers: HashMap<String, Value> = HashMap::new();
        while answers.len() < ids.len() {
            let Some(event) = self.read() else { break };
            match event["id"].as_str() {
                Some(id) if event["event"] == "response" && ids.iter().any(|i| i == id) => {
                    answers.insert(id.to_string(), event);
                }
                _ => self.waiting.push_back(event),
            }
        }
        ids.iter()
            .map(|id| answers.get(id).and_then(|answer| serde_json::from_str(answer["body"].as_str()?).ok()))
            .collect()
    }
}

#[derive(Clone)]
struct Bridge {
    ip: String,
    user: String,
}

impl Bridge {
    fn load() -> Option<Bridge> {
        let saved: Value = serde_json::from_str(&fs::read_to_string(SAVED).ok()?).ok()?;
        Some(Bridge { ip: saved["ip"].as_str()?.to_string(), user: saved["user"].as_str()?.to_string() })
    }

    fn save(&self) {
        let _ = fs::write(SAVED, json!({"ip": self.ip, "user": self.user}).to_string());
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}/api/{}/{}", self.ip, self.user, path)
    }
}

/// Bridge addresses from Hue's discovery service. It lists every bridge seen behind this internet connection, old ones
/// and ones on other networks too, so the callers ask all of them at once, with a short timeout. Hue limits how often
/// it may be asked, so only a press or a bridge that moved asks it.
fn candidates(events: &mut Events) -> Vec<String> {
    let found = events.http(vec![json!({"url": "https://discovery.meethue.com/", "timeout": 5})]).remove(0);
    let list = found.and_then(|list| list.as_array().cloned()).unwrap_or_default();
    list.iter().filter_map(|bridge| bridge["internalipaddress"].as_str().map(String::from)).collect()
}

/// Asks every bridge for a key: only one whose button was pressed in the last 30 seconds says yes.
fn pair(events: &mut Events) -> Result<Bridge, &'static str> {
    let ips = candidates(events);
    let body = json!({"devicetype": "keycrate#mac"}).to_string();
    let requests = ips.iter().map(|ip| json!({"method": "POST", "url": format!("http://{ip}/api"), "body": body, "timeout": 3}));
    let mut reached = false;
    for (ip, answer) in ips.iter().zip(events.http(requests.collect())) {
        let Some(answer) = answer else { continue };
        reached = true;
        if let Some(user) = answer[0]["success"]["username"].as_str() {
            let bridge = Bridge { ip: ip.clone(), user: user.to_string() };
            bridge.save();
            return Ok(bridge);
        }
    }
    Err(if reached { "Press bridge" } else { "No bridge" })
}

/// The bridge got a new address: find the one that still knows our key.
fn refind(events: &mut Events, bridge: &Bridge) -> Option<Bridge> {
    let ips = candidates(events);
    let requests = ips.iter().map(|ip| json!({"url": format!("http://{ip}/api/{}/lights", bridge.user), "timeout": 3}));
    let answers = events.http(requests.collect());
    let (ip, _) = ips.into_iter().zip(answers).find(|(_, answer)| answer.as_ref().is_some_and(Value::is_object))?;
    let moved = Bridge { ip, user: bridge.user.clone() };
    moved.save();
    Some(moved)
}

/// What the bridge says about its rooms, zones, lights and scenes. Group "0" is all lights.
struct Lights {
    groups: Value,
    lights: Value,
    scenes: Value,
}

/// A room, zone or light that a key switches.
struct Target {
    path: String,          // where to PUT {"on": …}
    group: Option<String>, // for a room or zone
    name: String,
    on: bool,
    brightness: f64,
}

impl Lights {
    /// By its name in the Hue app, in any case; empty means all lights.
    fn find(&self, name: &str) -> Option<Target> {
        let wanted = name.trim().to_lowercase();
        let named = |item: &&Value| wanted.is_empty() || item["name"].as_str().is_some_and(|n| n.to_lowercase() == wanted);
        let group = if wanted.is_empty() { Some(("0", &self.groups["0"])) } else { None };
        if let Some((id, group)) = group.or_else(|| self.groups.as_object()?.iter().map(|(id, g)| (id.as_str(), g)).find(|(_, g)| named(g))) {
            return Some(Target {
                path: format!("groups/{id}/action"),
                group: Some(id.to_string()),
                name: group["name"].as_str().unwrap_or("All lights").to_string(),
                on: group["state"]["any_on"].as_bool().unwrap_or(false),
                brightness: group["action"]["bri"].as_f64().unwrap_or(254.0) / 254.0,
            });
        }
        let (id, light) = self.lights.as_object()?.iter().find(|(_, light)| named(light))?;
        Some(Target {
            path: format!("lights/{id}/state"),
            group: None,
            name: light["name"].as_str().unwrap_or_default().to_string(),
            on: light["state"]["on"].as_bool().unwrap_or(false) && light["state"]["reachable"].as_bool().unwrap_or(true),
            brightness: light["state"]["bri"].as_f64().unwrap_or(254.0) / 254.0,
        })
    }

    /// A scene by name; with a room, that room's scene of that name. Returns the group to recall it in, and its id.
    fn scene(&self, name: &str, room: &str) -> Option<(String, String)> {
        let wanted = name.trim().to_lowercase();
        let group = if room.trim().is_empty() { None } else { Some(self.find(room)?.group?) };
        let (id, scene) = self.scenes.as_object()?.iter().find(|(_, scene)| {
            scene["name"].as_str().is_some_and(|n| n.to_lowercase() == wanted)
                && group.as_deref().is_none_or(|group| scene["group"].as_str() == Some(group))
        })?;
        Some((scene["group"].as_str().unwrap_or("0").to_string(), id.clone()))
    }
}

/// Everything one deck opening knows.
struct Hue {
    events: Events,
    keys: HashMap<String, (String, Value)>, // deck key → its action and settings
    bridge: Option<Bridge>,
    lights: Option<Lights>,
    status: Option<&'static str>, // what every key says instead: "Pair", "Press bridge", "No bridge", "Offline"
    refound: bool,                // asked the discovery service already
}

impl Hue {
    fn setting<'a>(&'a self, key: &str, name: &str) -> &'a str {
        self.keys.get(key).and_then(|(_, settings)| settings[name].as_str()).unwrap_or_default()
    }

    fn refresh(&mut self) {
        let Some(bridge) = self.bridge.clone() else { return self.status = Some("Pair") };
        let scenes = self.keys.values().any(|(action, _)| action == "scene");
        let mut paths = vec!["groups", "lights", "groups/0"];
        if scenes {
            paths.push("scenes");
        }
        let answers = self.events.http(paths.iter().map(|path| json!({"url": bridge.url(path), "timeout": 3})).collect());
        let Some(mut answers) = answers.into_iter().collect::<Option<Vec<Value>>>() else {
            if !self.refound {
                self.refound = true;
                if let Some(moved) = refind(&mut self.events, &bridge) {
                    self.bridge = Some(moved);
                    return self.refresh();
                }
            }
            return self.status = Some("Offline");
        };
        if answers[0][0]["error"]["type"] == 1 { // "unauthorized user": someone removed KeyCrate in the Hue app
            let _ = fs::remove_file(SAVED);
            (self.bridge, self.lights, self.status) = (None, None, Some("Pair"));
            return;
        }
        let all = answers.remove(2);
        let mut groups = answers.remove(0);
        groups["0"] = json!({"name": "All lights", "state": all["state"], "action": all["action"]});
        let scenes = if scenes { answers.remove(1) } else { json!({}) };
        self.lights = Some(Lights { groups, lights: answers.remove(0), scenes });
        self.status = None;
    }

    fn show(&self, key: &str) {
        let Some((action, _)) = self.keys.get(key) else { return };
        if let Some(status) = self.status {
            let symbol = if status == "Offline" || status == "No bridge" { "wifi.slash" } else { "link" };
            return send(json!({"key": key, "title": status, "symbol": symbol, "level": 0}));
        }
        let Some(lights) = &self.lights else { return };
        if action == "scene" {
            let found = lights.scene(self.setting(key, "scene"), self.setting(key, "room")).is_some();
            let title = if found { self.setting(key, "scene") } else { "Not found" };
            return send(json!({"key": key, "title": title, "symbol": "paintpalette", "level": 0}));
        }
        match lights.find(self.setting(key, "room")) {
            Some(target) => send(json!({
                "key": key,
                "title": target.name,
                "symbol": if target.on { "lightbulb.fill" } else { "lightbulb" },
                "level": if target.on { target.brightness } else { 0.0 },
            })),
            None => send(json!({"key": key, "title": "Not found", "symbol": "lightbulb.slash", "level": 0})),
        }
    }

    fn press(&mut self, key: &str) {
        if self.bridge.is_none() {
            match pair(&mut self.events) {
                Ok(bridge) => {
                    self.bridge = Some(bridge);
                    self.refresh();
                }
                Err(status) => self.status = Some(status),
            }
            return self.show_all();
        }
        if self.lights.is_none() {
            self.refresh();
        }
        let (Some(bridge), Some(lights)) = (self.bridge.clone(), &self.lights) else { return self.show(key) };
        let (action, _) = &self.keys[key];
        let change = if action == "scene" {
            lights.scene(self.setting(key, "scene"), self.setting(key, "room"))
                .map(|(group, scene)| (format!("groups/{group}/action"), json!({"scene": scene})))
        } else {
            lights.find(self.setting(key, "room")).map(|target| {
                // Shown right away, for a deck kept open with Shift; the next tick shows what the bridge says.
                send(json!({"key": key, "symbol": if target.on { "lightbulb" } else { "lightbulb.fill" },
                            "level": if target.on { 0.0 } else { target.brightness }}));
                (target.path, json!({"on": !target.on}))
            })
        };
        if let Some((path, body)) = change {
            self.events.http(vec![json!({"method": "PUT", "url": bridge.url(&path), "body": body.to_string(), "timeout": 3})]);
        }
    }

    fn show_all(&self) {
        for key in self.keys.keys() {
            self.show(key);
        }
    }
}

fn main() {
    let bridge = Bridge::load();
    let mut hue = Hue {
        events: Events { stdin: io::stdin().lines(), waiting: VecDeque::new(), next_id: 0 },
        keys: HashMap::new(),
        status: if bridge.is_none() { Some("Pair") } else { None },
        bridge,
        lights: None,
        refound: false,
    };
    while let Some(event) = hue.events.next() {
        let key = event["key"].as_str().unwrap_or_default().to_string();
        match event["event"].as_str().unwrap_or_default() {
            "appear" => {
                let action = event["action"].as_str().unwrap_or_default().to_string();
                hue.keys.insert(key.clone(), (action, event["settings"].clone()));
                if hue.lights.is_none() && hue.bridge.is_some() {
                    hue.refresh(); // the first key fetches for all of them
                }
                hue.show(&key);
            }
            "tick" if hue.bridge.is_some() && hue.keys.values().any(|(action, _)| action == "toggle") => {
                hue.refresh(); // someone may have switched a light in the Hue app
                hue.show_all();
            }
            "press" if hue.keys.contains_key(&key) => hue.press(&key),
            _ => {}
        }
    }
}
