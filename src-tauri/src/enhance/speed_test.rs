use anyhow::{Result, bail};
use serde_yaml_ng::{Mapping, Value};
use std::{
    collections::BTreeSet,
    net::TcpListener,
    sync::{
        OnceLock,
        atomic::{AtomicU16, Ordering},
    },
};

pub(crate) const SPEED_TEST_LISTENER: &str = "verge-speed-test";
pub(crate) const SPEED_TEST_GROUP: &str = "__verge_speed_test__";

const SPEED_TEST_PORT_START: u16 = 17899;
const SPEED_TEST_PORT_END: u16 = 17949;

static SPEED_TEST_PORT: AtomicU16 = AtomicU16::new(0);
static SPEED_TEST_USER: OnceLock<String> = OnceLock::new();
static SPEED_TEST_PASSWORD: OnceLock<String> = OnceLock::new();

pub(crate) fn apply(config: &mut Mapping) -> Result<()> {
    let port = speed_test_port(config)?;
    let username = SPEED_TEST_USER.get_or_init(|| nanoid::nanoid!(20)).clone();
    let password = SPEED_TEST_PASSWORD.get_or_init(|| nanoid::nanoid!(24)).clone();

    install_group(config);
    install_listener(config, port, &username, &password);
    Ok(())
}

pub(crate) fn listener_endpoint() -> Result<(u16, &'static str, &'static str)> {
    let port = SPEED_TEST_PORT.load(Ordering::Acquire);
    if port == 0 {
        bail!("speed test listener has not been initialized");
    }
    let username = SPEED_TEST_USER
        .get()
        .ok_or_else(|| anyhow::anyhow!("speed test listener credentials are unavailable"))?;
    let password = SPEED_TEST_PASSWORD
        .get()
        .ok_or_else(|| anyhow::anyhow!("speed test listener credentials are unavailable"))?;
    Ok((port, username.as_str(), password.as_str()))
}

fn install_group(config: &mut Mapping) {
    let mut members = vec![Value::from("DIRECT"), Value::from("GLOBAL")];
    if let Some(groups) = config.get("proxy-groups").and_then(Value::as_sequence) {
        for group in groups {
            let Some(name) = group.get("name").and_then(Value::as_str) else {
                continue;
            };
            if name == SPEED_TEST_GROUP || name == "DIRECT" || name == "GLOBAL" {
                continue;
            }
            let value = Value::from(name);
            if !members.contains(&value) {
                members.push(value);
            }
        }
    }

    let mut group = Mapping::new();
    group.insert("name".into(), SPEED_TEST_GROUP.into());
    group.insert("type".into(), "select".into());
    group.insert("hidden".into(), true.into());
    group.insert("proxies".into(), members.into());

    let mut groups = config
        .get("proxy-groups")
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    groups.retain(|group| group.get("name").and_then(Value::as_str) != Some(SPEED_TEST_GROUP));
    groups.push(Value::Mapping(group));
    config.insert("proxy-groups".into(), groups.into());
}

fn install_listener(config: &mut Mapping, port: u16, username: &str, password: &str) {
    let mut listeners = config
        .get("listeners")
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    listeners.retain(|listener| {
        listener.get("name").and_then(Value::as_str) != Some(SPEED_TEST_LISTENER)
    });

    let mut listener = Mapping::new();
    listener.insert("name".into(), SPEED_TEST_LISTENER.into());
    listener.insert("type".into(), "http".into());
    listener.insert("listen".into(), "127.0.0.1".into());
    listener.insert("port".into(), port.into());
    listener.insert("proxy".into(), SPEED_TEST_GROUP.into());
    listener.insert(
        "users".into(),
        Value::Sequence(vec![Value::Mapping({
            let mut user = Mapping::new();
            user.insert("username".into(), username.into());
            user.insert("password".into(), password.into());
            user
        })]),
    );
    listeners.push(Value::Mapping(listener));
    config.insert("listeners".into(), listeners.into());
}

fn speed_test_port(config: &Mapping) -> Result<u16> {
    let current = SPEED_TEST_PORT.load(Ordering::Acquire);
    if current != 0 {
        return Ok(current);
    }

    let mut used_ports = BTreeSet::new();
    collect_used_ports(&Value::Mapping(config.clone()), &mut used_ports);

    for candidate in SPEED_TEST_PORT_START..=SPEED_TEST_PORT_END {
        if !used_ports.contains(&candidate) && TcpListener::bind(("127.0.0.1", candidate)).is_ok() {
            SPEED_TEST_PORT.store(candidate, Ordering::Release);
            return Ok(candidate);
        }
    }

    bail!("no loopback port is available for the speed test listener")
}

fn collect_used_ports(value: &Value, ports: &mut BTreeSet<u16>) {
    match value {
        Value::Mapping(mapping) => {
            for (key, value) in mapping {
                let port_key = key
                    .as_str()
                    .is_some_and(|key| key == "port" || key.ends_with("-port"));
                if port_key
                    && let Some(port) = value
                        .as_u64()
                        .or_else(|| value.as_str().and_then(|port| port.parse().ok()))
                        .and_then(|port| u16::try_from(port).ok())
                {
                    ports.insert(port);
                }
                collect_used_ports(value, ports);
            }
        }
        Value::Sequence(sequence) => {
            for value in sequence {
                collect_used_ports(value, ports);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{
        SPEED_TEST_GROUP,
        SPEED_TEST_LISTENER,
        apply,
        listener_endpoint,
    };
    use serde_yaml_ng::{Mapping, Value};

    #[test]
    fn installs_an_isolated_loopback_listener_and_hidden_selector() -> anyhow::Result<()> {
        let mut config: Mapping = serde_yaml_ng::from_str(
            "
proxy-groups:
- { name: Proxy, type: select, proxies: [DIRECT] }
listeners:
- { name: existing, type: http, port: 20000 }
",
        )?;

        apply(&mut config)?;

        let groups = config["proxy-groups"]
            .as_sequence()
            .ok_or_else(|| anyhow::anyhow!("missing proxy groups"))?;
        let hidden = groups
            .iter()
            .find(|group| group.get("name").and_then(Value::as_str) == Some(SPEED_TEST_GROUP))
            .ok_or_else(|| anyhow::anyhow!("missing speed test group"))?;
        assert_eq!(
            hidden.get("hidden").and_then(Value::as_bool),
            Some(true)
        );
        let proxies = hidden
            .get("proxies")
            .and_then(Value::as_sequence)
            .ok_or_else(|| anyhow::anyhow!("missing speed test group members"))?;
        assert_eq!(
            proxies.as_slice(),
            [
                Value::from("DIRECT"),
                Value::from("GLOBAL"),
                Value::from("Proxy")
            ]
            .as_slice()
        );

        let listeners = config["listeners"]
            .as_sequence()
            .ok_or_else(|| anyhow::anyhow!("missing listeners"))?;
        let listener = listeners
            .iter()
            .find(|listener| {
                listener.get("name").and_then(Value::as_str) == Some(SPEED_TEST_LISTENER)
            })
            .ok_or_else(|| anyhow::anyhow!("missing speed test listener"))?;
        assert_eq!(
            listener.get("listen").and_then(Value::as_str),
            Some("127.0.0.1")
        );
        assert_eq!(
            listener.get("proxy").and_then(Value::as_str),
            Some(SPEED_TEST_GROUP)
        );
        assert!(
            listener
                .get("users")
                .and_then(Value::as_sequence)
                .is_some_and(|users| !users.is_empty())
        );

        let (port, username, password) = listener_endpoint()?;
        assert_ne!(port, 0);
        assert!(!username.is_empty());
        assert!(!password.is_empty());
        Ok(())
    }
}
