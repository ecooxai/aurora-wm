//! Read-only inventory from the system and the current desktop user's managers.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::process::{Command, Stdio};

#[derive(Default)]
pub(crate) struct Inventory {
    pub(crate) user: ServiceScope,
    pub(crate) system: ServiceScope,
    pub(crate) other_listeners: Vec<String>,
    pub(crate) listener_error: Option<String>,
    pub(crate) apps: Vec<(String, String)>,
}

#[derive(Default)]
pub(crate) struct ServiceScope {
    pub(crate) units: BTreeMap<String, Unit>,
    pub(crate) errors: Vec<(&'static str, String)>,
}

#[derive(Default)]
pub(crate) struct Unit {
    pub(crate) runtime: String,
    pub(crate) install: String,
    pub(crate) description: String,
    pub(crate) listeners: BTreeSet<String>,
}

impl Unit {
    pub(crate) fn status(&self) -> String {
        [&self.runtime, &self.install].into_iter().filter(|part| !part.is_empty())
            .map(String::as_str).collect::<Vec<_>>().join(" · ")
    }
}

// Bound stdout as well as runtime. Pipe directly from the program so a large list cannot
// fill a pipe while we wait for the process. GNU timeout also reaps a stalled systemctl.
fn capture(program: &str, args: &[&str]) -> Result<String, String> {
    const LIMIT: u64 = 8 * 1024 * 1024;
    let mut child = Command::new("timeout").args(["--kill-after=1s", "4s", program])
        .args(args).env("LC_ALL", "C").env("SYSTEMD_COLORS", "0")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("{program}: {e}"))?;
    let mut bytes = Vec::new();
    let read = child.stdout.take().unwrap().take(LIMIT + 1).read_to_end(&mut bytes);
    let status = child.wait().map_err(|e| format!("{program}: {e}"))?;
    read.map_err(|e| format!("{program}: {e}"))?;
    if bytes.len() as u64 > LIMIT { return Err(format!("{program} output exceeded the inventory limit")); }
    if !status.success() { return Err(format!("{program} exited with {status}")); }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn list_scope(user: bool) -> ServiceScope {
    let scope = if user { "--user" } else { "--system" };
    let ctl = |args: &[&str]| {
        let mut options = vec![scope, "--no-pager", "--no-legend", "--full", "--plain"];
        options.extend_from_slice(args);
        capture("systemctl", &options)
    };
    let mut data = ServiceScope::default();
    match ctl(&["list-units", "--all", "--type=service"]) {
        Ok(text) => data.add_loaded(&text),
        Err(e) => data.errors.push(("list-units", format!("Runtime states unavailable · {e}"))),
    }
    match ctl(&["list-unit-files", "--type=service"]) {
        Ok(text) => data.add_files(&text),
        Err(e) => data.errors.push(("list-unit-files", format!("Installed unit files unavailable · {e}"))),
    }
    match ctl(&["list-sockets", "--show-types"]) {
        Ok(text) => data.add_sockets(&text),
        Err(e) => data.errors.push(("list-sockets", format!("Socket activation unavailable · {e}"))),
    }
    data
}

impl ServiceScope {
    fn add_loaded(&mut self, text: &str) {
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            let (Some(name), Some(load), Some(active), Some(sub)) =
                (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
            if !name.ends_with(".service") { continue; }
            let unit = self.units.entry(name.into()).or_default();
            unit.runtime = if load == "loaded" { format!("{active}/{sub}") } else { format!("{load} · {active}/{sub}") };
            unit.description = parts.collect::<Vec<_>>().join(" ");
        }
    }

    fn add_files(&mut self, text: &str) {
        for line in text.lines() {
            let mut fields = line.split_whitespace();
            if let (Some(name), Some(state)) = (fields.next(), fields.next()) {
                if name.ends_with(".service") {
                    self.units.entry(name.into()).or_default().install = state.into();
                }
            }
        }
    }

    fn add_sockets(&mut self, text: &str) {
        for line in text.lines() {
            let fields: Vec<_> = line.split_whitespace().collect();
            let Some(unit_pos) = fields.iter().position(|f| f.ends_with(".socket")) else { continue };
            let before = &fields[..unit_pos];
            let transport = before.iter().find_map(|s| {
                if s.eq_ignore_ascii_case("stream") { Some("TCP") }
                else if s.eq_ignore_ascii_case("datagram") { Some("UDP") } else { None }
            });
            let address = before.iter().find(|s| !s.starts_with('/') && !s.starts_with('@') &&
                s.rsplit(':').next().and_then(|v| v.parse::<u16>().ok()).is_some());
            let (Some(transport), Some(address)) = (transport, address) else { continue };
            let socket = fields[unit_pos];
            for target in &fields[unit_pos + 1..] {
                if target.ends_with(".service") {
                    self.units.entry((*target).into()).or_default().listeners
                        .insert(format!("{transport} {address} (via {socket})"));
                }
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Owner {
    User(u32, String),
    System(String),
}

fn service_cgroup(text: &str) -> Option<Owner> {
    let path = text.lines().filter_map(|line| {
        let mut fields = line.splitn(3, ':');
        let hierarchy = fields.next()?;
        let controller = fields.next()?;
        let path = fields.next()?;
        (controller.split(',').any(|c| c == "name=systemd") ||
            (hierarchy == "0" && controller.is_empty())).then_some(path)
    }).next()?;
    let mut scope = None;
    let mut unit = None;
    for part in path.split('/') {
        if let Some(id) = part.strip_prefix("user@").and_then(|s| s.strip_suffix(".service"))
            .and_then(|s| s.parse::<u32>().ok()) {
            scope = Some(id);
            unit = None;
        } else if part.ends_with(".service") {
            unit = Some(part);
        } else if part.ends_with(".scope") {
            unit = None;
        }
    }
    let name = unit?.to_owned();
    Some(match scope { Some(uid) => Owner::User(uid, name), None => Owner::System(name) })
}

impl Inventory {
    fn add_listeners(&mut self, ss: &str, uid: u32, mut owner: impl FnMut(u32) -> Option<Owner>) {
        let mut other = BTreeSet::new();
        for line in ss.lines() {
            let fields: Vec<_> = line.split_whitespace().collect();
            if fields.len() < 6 { continue; }
            let proto = match (fields[0], fields[1]) {
                ("tcp" | "tcp6", "LISTEN") => "TCP",
                ("udp" | "udp6", "UNCONN") => "UDP",
                _ => continue,
            };
            let endpoint = format!("{proto} {}", fields[4]);
            let mut associated = false;
            // ss -e may disclose the socket cgroup even when -p cannot show the owner.
            let socket_owner = fields.iter().find_map(|f| f.strip_prefix("cgroup:"))
                .filter(|path| path.starts_with('/')).and_then(|path| service_cgroup(&format!("0::{path}")));
            let process_owners = line.split("pid=").skip(1).filter_map(|tail| {
                let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
                owner(tail[..digits].parse().ok()?)
            });
            for candidate in process_owners.chain(socket_owner) {
                let unit = match candidate {
                    Owner::User(id, name) if id == uid => self.user.units.get_mut(&name),
                    Owner::System(name) => self.system.units.get_mut(&name),
                    _ => None,
                };
                if let Some(unit) = unit {
                    unit.listeners.insert(endpoint.clone());
                    associated = true;
                }
            }
            if !associated { other.insert(endpoint); }
        }
        self.other_listeners = other.into_iter().collect();
    }
}

pub(crate) fn read() -> Inventory {
    // The WM runs as the seat user. Inherit its session bus and runtime directory for --user.
    let (user, system, sockets) = std::thread::scope(|scope| {
        let user = scope.spawn(|| list_scope(true));
        let sockets = scope.spawn(|| capture("ss", &["-H", "-n", "-l", "-t", "-u", "-p", "-e"]));
        let system = list_scope(false);
        (user.join().unwrap_or_default(), system, sockets.join().unwrap_or_else(|_| Err("Listener probe unavailable".into())))
    });
    let mut data = Inventory { user, system, apps: super::read_autostart_apps(), ..Inventory::default() };
    match sockets {
        Ok(text) => {
            let mut cache = HashMap::new();
            let uid = unsafe { libc::geteuid() };
            data.add_listeners(&text, uid, |pid| cache.entry(pid).or_insert_with(|| {
                fs::read_to_string(format!("/proc/{pid}/cgroup")).ok().and_then(|s| service_cgroup(&s))
            }).clone());
        }
        Err(e) => data.listener_error = Some(format!("Listening endpoints unavailable · {e}")),
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_installed_only_transient_template_and_distinct_user_and_system_names() {
        let mut inventory = Inventory::default();
        inventory.user.add_loaded("same.service loaded active running User listener\ntransient.service loaded inactive dead Temporary");
        inventory.user.add_files("same.service enabled enabled\nexample@.service disabled enabled\nhelper.service static -");
        inventory.system.add_loaded("same.service loaded failed failed System listener");
        inventory.system.add_files("same.service disabled enabled");
        assert_eq!(inventory.user.units.len(), 4);
        assert_eq!(inventory.user.units["example@.service"].status(), "disabled");
        assert_eq!(inventory.user.units["same.service"].status(), "active/running · enabled");
        assert_eq!(inventory.system.units["same.service"].status(), "failed/failed · disabled");
    }

    #[test]
    fn socket_cgroup_can_attribute_a_hidden_pid_without_exposing_other_users() {
        let mut data = Inventory::default();
        data.system.add_files("server.service enabled enabled");
        data.user.add_files("server.service enabled enabled");
        data.add_listeners("tcp LISTEN 0 1 127.0.0.1:48123 0.0.0.0:* ino:1 cgroup:/system.slice/server.service
odp ignored
udp UNCONN 0 0 [::]:48124 [::]:* cgroup:/user.slice/user-1001.slice/user@1001.service/app.slice/server.service", 1000, |_| None);
        assert!(data.system.units["server.service"].listeners.contains("TCP 127.0.0.1:48123"));
        assert!(data.user.units["server.service"].listeners.is_empty());
        assert_eq!(data.other_listeners, ["UDP [::]:48124"]);
    }

    #[test]
    fn separates_per_process_attribution_socket_activation_and_hidden_owners() {
        let mut data = Inventory::default();
        data.user.add_files("test.service enabled enabled");
        data.system.add_files("test.service disabled enabled\nuser@1000.service static -");
        data.system.add_sockets("127.0.0.1:443 Stream https.socket test.service\n/run/test:42 Stream local.socket test.service");
        data.add_listeners("udp UNCONN 0 0 [::]:42 [::]:* users:((\"app\",pid=81,fd=2))\ntcp LISTEN 0 1 127.0.0.1:80 0.0.0.0:*\ntcp LISTEN 0 1 [::]:99 [::]:* users:((\"other\",pid=82,fd=3))", 1000, |pid| {
            service_cgroup(&format!("0::/user.slice/user-1000.slice/user@{}.service/app.slice/test.service", if pid == 81 {1000} else {1001}))
        });
        assert_eq!(data.user.units["test.service"].listeners.iter().next().unwrap(), "UDP [::]:42");
        assert_eq!(data.system.units["test.service"].listeners.iter().next().unwrap(), "TCP 127.0.0.1:443 (via https.socket)");
        assert!(data.system.units["user@1000.service"].listeners.is_empty());
        assert_eq!(data.other_listeners, ["TCP 127.0.0.1:80", "TCP [::]:99"]);
        assert_eq!(service_cgroup("0::/user.slice/user@1000.service/init.scope"), None);
    }
}
