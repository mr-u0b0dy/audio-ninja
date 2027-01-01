// SPDX-License-Identifier: Apache-2.0

//! The outputs of an Auracast broadcast. PipeWire has one for the left side and
//! one for the right, and here they are joined to one.

use super::bluetooth::{other_prop, BluetoothOutput, NO_ADDRESS};
use super::*;

/// The server's name for the joined output.
const JOINED: &str = "audio_ninja_auracast";
/// Its [`BluetoothOutput::key`].
pub(crate) const KEY: &str = "auracast";
const LABEL: &str = "Auracast broadcast";
/// Older ones set up broadcasts in other ways, or lose them.
const OLDEST: (u32, u32) = (1, 6);

/// The two outputs that one adapter broadcasts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Sides {
    left: String,
    right: String,
    /// They are broadcast now.
    pub on_air: bool,
    /// Neither plays, and both gave the radio back.
    pub asleep: bool,
}

/// The sides that the adapter at BlueZ's path `adapter` has, if it has any.
pub(crate) fn sides(adapter: &str) -> Result<Option<Sides>> {
    sides_at(&server_path()?, adapter)
}

/// Make the two one output, unless they are.
pub(crate) fn join(sides: &Sides) -> Result<()> {
    join_at(&server_path()?, sides)
}

/// Take both sides off the radio now. By itself the server does that some seconds
/// after they were played to.
pub(crate) fn suspend(sides: &Sides) -> Result<()> {
    suspend_at(&server_path()?, sides)
}

/// Make them two again. False if they were.
pub(crate) fn part() -> Result<bool> {
    part_at(&server_path()?)
}

fn sides_at(path: &Path, adapter: &str) -> Result<Option<Sides>> {
    let mut server = Server::connect(path)?;
    let info: pa::ServerInfo = server.ask(Command::GetServerInfo)?;
    let name = info.server_name.as_deref().map(text).unwrap_or_default();
    check(&name)?;
    Ok(sides_in(&server.outputs()?, adapter))
}

/// `name` is "PulseAudio (on PipeWire 1.6.2)", or "pulseaudio".
fn check(name: &str) -> Result<()> {
    let Some((_, version)) = name.split_once("PipeWire ") else {
        return Err(InputError::BackendError(
            "Broadcasting needs PipeWire. This computer uses PulseAudio.".into(),
        ));
    };
    let version = version.trim_end_matches(')');
    let mut numbers = version.split('.').map_while(|n| n.parse::<u32>().ok());
    let number = (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0));
    if number < OLDEST {
        let (major, minor) = OLDEST;
        return Err(InputError::BackendError(format!(
            "Broadcasting needs PipeWire {major}.{minor} or newer. This computer has {version}."
        )));
    }
    Ok(())
}

fn sides_in(outputs: &[pa::SinkInfo], adapter: &str) -> Option<Sides> {
    let on_adapter = |o: &&pa::SinkInfo| {
        let of = |key| other_prop(&o.props, key).unwrap_or_default();
        let path = of(c"api.bluez5.path");
        of(c"api.bluez5.address").starts_with(NO_ADDRESS)
            && path
                .strip_prefix(adapter)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    let side = |position: pa::ChannelPosition| {
        outputs.iter().filter(on_adapter).find(|o| {
            let mut channels = o.channel_map.into_iter();
            channels.next() == Some(position) && channels.next().is_none()
        })
    };
    let (left, right) = (
        side(pa::ChannelPosition::FrontLeft)?,
        side(pa::ChannelPosition::FrontRight)?,
    );
    let both = |state| left.state == state && right.state == state;
    Some(Sides {
        left: text(&left.name),
        right: text(&right.name),
        on_air: both(pa::SinkState::Running),
        asleep: both(pa::SinkState::Suspended),
    })
}

/// What PipeWire is told. Each side takes its own channel.
fn arguments(sides: &Sides) -> String {
    format!(
        "sink_name={JOINED} sinks={},{} remix=no channels=2 channel_map=front-left,front-right \
         sink_properties='device.description=\"{LABEL}\" priority.session=\"0\"'",
        sides.left, sides.right
    )
}

/// It plays like a speaker.
pub(super) fn joined_in(outputs: &[pa::SinkInfo]) -> Option<BluetoothOutput> {
    let joined = outputs.iter().any(|o| text(&o.name) == JOINED);
    joined.then(joined_output)
}

pub(super) fn joined_output() -> BluetoothOutput {
    BluetoothOutput {
        key: KEY.into(),
        name: JOINED.into(),
        label: LABEL.into(),
        le_audio: true,
    }
}

/// The modules that made [`JOINED`], with what they were told.
fn joined(server: &mut Server) -> Result<Vec<(u32, String)>> {
    let modules: Vec<pa::ModuleInfo> = server.ask(Command::GetModuleInfoList)?;
    Ok(modules
        .iter()
        .filter(|m| m.name.as_c_str() == c"module-combine-sink")
        .filter_map(|m| Some((m.index, text(m.argument.as_ref()?))))
        .filter(|(_, told)| told.contains(&format!("sink_name={JOINED} ")))
        .collect())
}

fn join_at(path: &Path, sides: &Sides) -> Result<()> {
    let mut server = Server::connect(path)?;
    let wanted = arguments(sides);
    let (right, wrong): (Vec<_>, Vec<_>) = joined(&mut server)?
        .into_iter()
        .partition(|(_, told)| *told == wanted);
    for (module, _) in wrong {
        server.request(Command::UnloadModule(module))?;
    }
    if right.is_empty() {
        server.request(Command::LoadModule(pa::LoadModuleParams {
            name: c_string("module-combine-sink"),
            arguments: Some(c_string(&wanted)),
        }))?;
    }
    Ok(())
}

fn suspend_at(path: &Path, sides: &Sides) -> Result<()> {
    let mut server = Server::connect(path)?;
    for side in [&sides.left, &sides.right] {
        server.request(Command::SuspendSink(pa::SuspendParams {
            device_index: None,
            device_name: Some(c_string(side)),
            suspend: true,
        }))?;
    }
    Ok(())
}

fn part_at(path: &Path) -> Result<bool> {
    let mut server = Server::connect(path)?;
    let joined = joined(&mut server)?;
    for (module, _) in &joined {
        server.request(Command::UnloadModule(*module))?;
    }
    Ok(!joined.is_empty())
}

#[cfg(test)]
mod tests {
    use super::super::tests::FakeServer;
    use super::*;

    const ADAPTER: &str = "/org/bluez/hci1";

    /// As PipeWire 1.6 describes one side.
    fn side(name: &str, position: pa::ChannelPosition, state: pa::SinkState) -> pa::SinkInfo {
        let mut output = pa::SinkInfo::new_dummy(1);
        output.name = c_string(name);
        output.channel_map = pa::ChannelMap::empty();
        output.channel_map.push(position);
        output.state = state;
        for (key, value) in [
            (c"device.api", "bluez5"),
            (c"api.bluez5.address", "00:00:00:00:00:00.2"),
            (c"api.bluez5.path", "/org/bluez/hci1/pac_bcast0/fd2"),
        ] {
            let value = c_string(value).into_bytes_with_nul();
            output.props.set_bytes(key, value);
        }
        output
    }

    fn on_every_adapter(state: pa::SinkState) -> Vec<pa::SinkInfo> {
        let (left, right) = (
            pa::ChannelPosition::FrontLeft,
            pa::ChannelPosition::FrontRight,
        );
        let mut other = side("other", left, state);
        let elsewhere = c_string("/org/bluez/hci10/pac_bcast0/fd0").into_bytes_with_nul();
        other.props.set_bytes(c"api.bluez5.path", elsewhere);
        vec![
            pa::SinkInfo::new_dummy(7),
            other,
            side("r", right, state),
            side("l", left, state),
        ]
    }

    #[test]
    fn test_finds_both_sides_of_one_adapter() {
        let outputs = on_every_adapter(pa::SinkState::Running);
        let sides = sides_in(&outputs, ADAPTER).unwrap();
        assert_eq!((&*sides.left, &*sides.right), ("l", "r"));
        assert!(sides.on_air && !sides.asleep);
        assert_eq!(sides_in(&outputs, "/org/bluez/hci10"), None, "one side");
        assert_eq!(sides_in(&outputs[..3], ADAPTER), None, "no left one yet");

        let sides = sides_in(&on_every_adapter(pa::SinkState::Suspended), ADAPTER);
        assert!(sides.is_some_and(|s| s.asleep && !s.on_air));
    }

    /// A broadcast has no address, so its sides aren't listed as speakers.
    #[test]
    fn test_only_the_joined_output_is_listed() {
        let server = FakeServer::start();
        let listed = || super::super::bluetooth::outputs_at(&server.path).unwrap();
        server
            .world()
            .outputs
            .extend(on_every_adapter(pa::SinkState::Idle));
        assert_eq!(listed(), []);
        server.world().add_output(JOINED, pa::SinkFlags::empty());
        assert_eq!(listed(), [joined_output()]);
    }

    #[test]
    fn test_joins_them_once_and_again_when_they_change() {
        let server = FakeServer::start();
        let sides = |left: &str| Sides {
            left: left.into(),
            right: "r".into(),
            on_air: false,
            asleep: true,
        };
        let told = || -> Vec<String> {
            let world = server.world();
            let all = world.modules.iter();
            all.map(|m| text(m.argument.as_ref().unwrap())).collect()
        };
        join_at(&server.path, &sides("l")).unwrap();
        let first = told();
        assert_eq!(first.len(), 1);
        for part in [
            "sink_name=audio_ninja_auracast ",
            " sinks=l,r ",
            " remix=no ",
            " channel_map=front-left,front-right ",
        ] {
            assert!(first[0].contains(part), "{}", first[0]);
        }
        join_at(&server.path, &sides("l")).unwrap();
        assert_eq!(told(), first, "it is there already");

        join_at(&server.path, &sides("new")).unwrap();
        let second = told();
        assert_eq!(second.len(), 1);
        assert!(second[0].contains(" sinks=new,r "));

        assert!(part_at(&server.path).unwrap());
        assert!(!part_at(&server.path).unwrap());
        assert!(told().is_empty());
    }

    #[test]
    fn test_what_can_broadcast() {
        let server = FakeServer::start();
        for (called, problem) in [
            ("PulseAudio (on PipeWire 1.6.2)", None),
            ("PulseAudio (on PipeWire 2.0.0)", None),
            ("PulseAudio (on PipeWire 1.4.10)", Some("has 1.4.10")),
            ("pulseaudio", Some("uses PulseAudio")),
        ] {
            server.world().called = called;
            match (sides_at(&server.path, ADAPTER), problem) {
                (Ok(None), None) => {}
                (Err(InputError::BackendError(e)), Some(problem)) => {
                    assert!(e.contains(problem), "{e}");
                }
                (other, _) => panic!("{called}: {other:?}"),
            }
        }
    }
}
