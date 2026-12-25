// SPDX-License-Identifier: Apache-2.0

//! The device description and the three service descriptions (SCPDs), made
//! from one table per service so they cannot drift from each other.

use crate::sink::dlna::xml::escape;

/// The services of a MediaRenderer:1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Service {
    AvTransport,
    RenderingControl,
    ConnectionManager,
}

/// `(argument, true if it comes back, its state variable)`
type Arg = (&'static str, bool, &'static str);
type Action = (&'static str, &'static [Arg]);
/// `(name, type, evented, allowed values)`
type Var = (&'static str, &'static str, bool, &'static [&'static str]);

const INSTANCE: Arg = ("InstanceID", false, "A_ARG_TYPE_InstanceID");

const AVT_ACTIONS: &[Action] = &[
    (
        "SetAVTransportURI",
        &[
            INSTANCE,
            ("CurrentURI", false, "AVTransportURI"),
            ("CurrentURIMetaData", false, "AVTransportURIMetaData"),
        ],
    ),
    (
        "GetMediaInfo",
        &[
            INSTANCE,
            ("NrTracks", true, "NumberOfTracks"),
            ("MediaDuration", true, "CurrentMediaDuration"),
            ("CurrentURI", true, "AVTransportURI"),
            ("CurrentURIMetaData", true, "AVTransportURIMetaData"),
            ("NextURI", true, "NextAVTransportURI"),
            ("NextURIMetaData", true, "NextAVTransportURIMetaData"),
            ("PlayMedium", true, "PlaybackStorageMedium"),
            ("RecordMedium", true, "RecordStorageMedium"),
            ("WriteStatus", true, "RecordMediumWriteStatus"),
        ],
    ),
    (
        "GetTransportInfo",
        &[
            INSTANCE,
            ("CurrentTransportState", true, "TransportState"),
            ("CurrentTransportStatus", true, "TransportStatus"),
            ("CurrentSpeed", true, "TransportPlaySpeed"),
        ],
    ),
    (
        "GetPositionInfo",
        &[
            INSTANCE,
            ("Track", true, "CurrentTrack"),
            ("TrackDuration", true, "CurrentTrackDuration"),
            ("TrackMetaData", true, "CurrentTrackMetaData"),
            ("TrackURI", true, "CurrentTrackURI"),
            ("RelTime", true, "RelativeTimePosition"),
            ("AbsTime", true, "AbsoluteTimePosition"),
            ("RelCount", true, "RelativeCounterPosition"),
            ("AbsCount", true, "AbsoluteCounterPosition"),
        ],
    ),
    (
        "GetDeviceCapabilities",
        &[
            INSTANCE,
            ("PlayMedia", true, "PossiblePlaybackStorageMedia"),
            ("RecMedia", true, "PossibleRecordStorageMedia"),
            ("RecQualityModes", true, "PossibleRecordQualityModes"),
        ],
    ),
    (
        "GetTransportSettings",
        &[
            INSTANCE,
            ("PlayMode", true, "CurrentPlayMode"),
            ("RecQualityMode", true, "CurrentRecordQualityMode"),
        ],
    ),
    (
        "GetCurrentTransportActions",
        &[INSTANCE, ("Actions", true, "CurrentTransportActions")],
    ),
    ("Stop", &[INSTANCE]),
    ("Play", &[INSTANCE, ("Speed", false, "TransportPlaySpeed")]),
    ("Pause", &[INSTANCE]),
    (
        "Seek",
        &[
            INSTANCE,
            ("Unit", false, "A_ARG_TYPE_SeekMode"),
            ("Target", false, "A_ARG_TYPE_SeekTarget"),
        ],
    ),
    ("Next", &[INSTANCE]),
    ("Previous", &[INSTANCE]),
];

const AVT_VARS: &[Var] = &[
    (
        "TransportState",
        "string",
        false,
        &[
            "STOPPED",
            "PAUSED_PLAYBACK",
            "PLAYING",
            "TRANSITIONING",
            "NO_MEDIA_PRESENT",
        ],
    ),
    (
        "TransportStatus",
        "string",
        false,
        &["OK", "ERROR_OCCURRED"],
    ),
    (
        "PlaybackStorageMedium",
        "string",
        false,
        &["NONE", "NETWORK"],
    ),
    ("RecordStorageMedium", "string", false, &["NOT_IMPLEMENTED"]),
    ("PossiblePlaybackStorageMedia", "string", false, &[]),
    ("PossibleRecordStorageMedia", "string", false, &[]),
    ("CurrentPlayMode", "string", false, &["NORMAL"]),
    ("TransportPlaySpeed", "string", false, &["1"]),
    (
        "RecordMediumWriteStatus",
        "string",
        false,
        &["NOT_IMPLEMENTED"],
    ),
    (
        "CurrentRecordQualityMode",
        "string",
        false,
        &["NOT_IMPLEMENTED"],
    ),
    ("PossibleRecordQualityModes", "string", false, &[]),
    ("NumberOfTracks", "ui4", false, &[]),
    ("CurrentTrack", "ui4", false, &[]),
    ("CurrentTrackDuration", "string", false, &[]),
    ("CurrentMediaDuration", "string", false, &[]),
    ("CurrentTrackMetaData", "string", false, &[]),
    ("CurrentTrackURI", "string", false, &[]),
    ("AVTransportURI", "string", false, &[]),
    ("AVTransportURIMetaData", "string", false, &[]),
    ("NextAVTransportURI", "string", false, &[]),
    ("NextAVTransportURIMetaData", "string", false, &[]),
    ("RelativeTimePosition", "string", false, &[]),
    ("AbsoluteTimePosition", "string", false, &[]),
    ("RelativeCounterPosition", "i4", false, &[]),
    ("AbsoluteCounterPosition", "i4", false, &[]),
    ("CurrentTransportActions", "string", false, &[]),
    ("LastChange", "string", true, &[]),
    (
        "A_ARG_TYPE_SeekMode",
        "string",
        false,
        &["REL_TIME", "ABS_TIME", "TRACK_NR"],
    ),
    ("A_ARG_TYPE_SeekTarget", "string", false, &[]),
    ("A_ARG_TYPE_InstanceID", "ui4", false, &[]),
];

const CHANNEL: Arg = ("Channel", false, "A_ARG_TYPE_Channel");

const RC_ACTIONS: &[Action] = &[
    (
        "ListPresets",
        &[INSTANCE, ("CurrentPresetNameList", true, "PresetNameList")],
    ),
    (
        "SelectPreset",
        &[INSTANCE, ("PresetName", false, "A_ARG_TYPE_PresetName")],
    ),
    (
        "GetMute",
        &[INSTANCE, CHANNEL, ("CurrentMute", true, "Mute")],
    ),
    (
        "SetMute",
        &[INSTANCE, CHANNEL, ("DesiredMute", false, "Mute")],
    ),
    (
        "GetVolume",
        &[INSTANCE, CHANNEL, ("CurrentVolume", true, "Volume")],
    ),
    (
        "SetVolume",
        &[INSTANCE, CHANNEL, ("DesiredVolume", false, "Volume")],
    ),
];

const RC_VARS: &[Var] = &[
    ("PresetNameList", "string", false, &[]),
    ("LastChange", "string", true, &[]),
    ("Mute", "boolean", false, &[]),
    // The range 0-100 is added below.
    ("Volume", "ui2", false, &[]),
    ("A_ARG_TYPE_Channel", "string", false, &["Master"]),
    ("A_ARG_TYPE_InstanceID", "ui4", false, &[]),
    (
        "A_ARG_TYPE_PresetName",
        "string",
        false,
        &["FactoryDefaults"],
    ),
];

const CM_ACTIONS: &[Action] = &[
    (
        "GetProtocolInfo",
        &[
            ("Source", true, "SourceProtocolInfo"),
            ("Sink", true, "SinkProtocolInfo"),
        ],
    ),
    (
        "GetCurrentConnectionIDs",
        &[("ConnectionIDs", true, "CurrentConnectionIDs")],
    ),
    (
        "GetCurrentConnectionInfo",
        &[
            ("ConnectionID", false, "A_ARG_TYPE_ConnectionID"),
            ("RcsID", true, "A_ARG_TYPE_RcsID"),
            ("AVTransportID", true, "A_ARG_TYPE_AVTransportID"),
            ("ProtocolInfo", true, "A_ARG_TYPE_ProtocolInfo"),
            (
                "PeerConnectionManager",
                true,
                "A_ARG_TYPE_ConnectionManager",
            ),
            ("PeerConnectionID", true, "A_ARG_TYPE_ConnectionID"),
            ("Direction", true, "A_ARG_TYPE_Direction"),
            ("Status", true, "A_ARG_TYPE_ConnectionStatus"),
        ],
    ),
];

const CM_VARS: &[Var] = &[
    ("SourceProtocolInfo", "string", true, &[]),
    ("SinkProtocolInfo", "string", true, &[]),
    ("CurrentConnectionIDs", "string", true, &[]),
    (
        "A_ARG_TYPE_ConnectionStatus",
        "string",
        false,
        &[
            "OK",
            "ContentFormatMismatch",
            "InsufficientBandwidth",
            "UnreliableChannel",
            "Unknown",
        ],
    ),
    ("A_ARG_TYPE_ConnectionManager", "string", false, &[]),
    (
        "A_ARG_TYPE_Direction",
        "string",
        false,
        &["Input", "Output"],
    ),
    ("A_ARG_TYPE_ProtocolInfo", "string", false, &[]),
    ("A_ARG_TYPE_ConnectionID", "i4", false, &[]),
    ("A_ARG_TYPE_AVTransportID", "i4", false, &[]),
    ("A_ARG_TYPE_RcsID", "i4", false, &[]),
];

impl Service {
    pub const ALL: [Service; 3] = [
        Service::AvTransport,
        Service::RenderingControl,
        Service::ConnectionManager,
    ];

    /// `AVTransport`, …: the name in types, ids and URLs.
    pub fn name(self) -> &'static str {
        match self {
            Service::AvTransport => "AVTransport",
            Service::RenderingControl => "RenderingControl",
            Service::ConnectionManager => "ConnectionManager",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    pub fn service_type(self) -> String {
        format!("urn:schemas-upnp-org:service:{}:1", self.name())
    }

    fn tables(self) -> (&'static [Action], &'static [Var]) {
        match self {
            Service::AvTransport => (AVT_ACTIONS, AVT_VARS),
            Service::RenderingControl => (RC_ACTIONS, RC_VARS),
            Service::ConnectionManager => (CM_ACTIONS, CM_VARS),
        }
    }

    /// The names of its actions.
    pub fn actions(self) -> impl Iterator<Item = &'static str> {
        self.tables().0.iter().map(|(n, _)| *n)
    }

    /// Its service description (SCPD).
    pub fn scpd(self) -> String {
        let (actions, vars) = self.tables();
        let mut x = String::from(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<scpd xmlns=\"urn:schemas-upnp-org:service-1-0\">\
<specVersion><major>1</major><minor>0</minor></specVersion><actionList>",
        );
        for (name, args) in actions {
            x.push_str(&format!("<action><name>{name}</name><argumentList>"));
            for (arg, out, var) in *args {
                x.push_str(&format!(
                    "<argument><name>{arg}</name><direction>{}</direction>\
<relatedStateVariable>{var}</relatedStateVariable></argument>",
                    if *out { "out" } else { "in" }
                ));
            }
            x.push_str("</argumentList></action>");
        }
        x.push_str("</actionList><serviceStateTable>");
        for (name, kind, evented, allowed) in vars {
            x.push_str(&format!(
                "<stateVariable sendEvents=\"{}\"><name>{name}</name><dataType>{kind}</dataType>",
                if *evented { "yes" } else { "no" }
            ));
            if !allowed.is_empty() {
                x.push_str("<allowedValueList>");
                for v in *allowed {
                    x.push_str(&format!("<allowedValue>{v}</allowedValue>"));
                }
                x.push_str("</allowedValueList>");
            }
            if *name == "Volume" {
                x.push_str(
                    "<allowedValueRange><minimum>0</minimum><maximum>100</maximum>\
<step>1</step></allowedValueRange>",
                );
            }
            x.push_str("</stateVariable>");
        }
        x.push_str("</serviceStateTable></scpd>");
        x
    }
}

/// The device description for a renderer called `name`.
pub fn device(udn: &str, name: &str) -> String {
    let mut services = String::new();
    for s in Service::ALL {
        let n = s.name();
        services.push_str(&format!(
            "<service><serviceType>{}</serviceType>\
<serviceId>urn:upnp-org:serviceId:{n}</serviceId><SCPDURL>/dlna/{n}/scpd.xml</SCPDURL>\
<controlURL>/dlna/{n}/control</controlURL><eventSubURL>/dlna/{n}/event</eventSubURL></service>",
            s.service_type()
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<root xmlns=\"urn:schemas-upnp-org:device-1-0\" xmlns:dlna=\"urn:schemas-dlna-org:device-1-0\">\
<specVersion><major>1</major><minor>0</minor></specVersion>\
<device><deviceType>urn:schemas-upnp-org:device:MediaRenderer:1</deviceType>\
<friendlyName>{}</friendlyName><manufacturer>Audio Ninja</manufacturer>\
<manufacturerURL>https://github.com/mr-u0b0dy/audio-ninja</manufacturerURL>\
<modelDescription>Audio Ninja renderer</modelDescription><modelName>Audio Ninja</modelName>\
<modelNumber>{}</modelNumber><UDN>uuid:{}</UDN><dlna:X_DLNADOC>DMR-1.50</dlna:X_DLNADOC>\
<serviceList>{services}</serviceList></device></root>",
        escape(name),
        env!("CARGO_PKG_VERSION"),
        escape(udn)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sink::dlna::http::Url;
    use crate::sink::dlna::{parse_description, xml};

    #[test]
    fn test_our_own_client_reads_the_description() {
        let doc = xml::parse(&device("abc-1", "Den & Kitchen")).unwrap();
        let base = Url::parse("http://10.0.0.5:49210/dlna/description.xml").unwrap();
        let d = parse_description(&doc, &base).unwrap();
        assert_eq!(d.udn, "abc-1");
        assert_eq!(d.name, "Den & Kitchen");
        assert_eq!(
            d.av_transport.control.to_string(),
            "http://10.0.0.5:49210/dlna/AVTransport/control"
        );
        assert!(d.rendering_control.is_some() && d.connection_manager.is_some());
    }

    /// Every argument's state variable is declared, and nothing twice.
    #[test]
    fn test_service_descriptions_hold_together() {
        for s in Service::ALL {
            let doc = xml::parse(&s.scpd()).unwrap();
            let table = doc.child("serviceStateTable").unwrap();
            let mut vars: Vec<String> = table
                .elements()
                .map(|v| v.child_text("name").unwrap())
                .collect();
            let n = vars.len();
            vars.sort();
            vars.dedup();
            assert_eq!(vars.len(), n, "{s:?}: a variable is declared twice");
            for a in doc.child("actionList").unwrap().elements() {
                for arg in a.child("argumentList").unwrap().elements() {
                    let var = arg.child_text("relatedStateVariable").unwrap();
                    assert!(vars.contains(&var), "{s:?}: {var} is not declared");
                }
            }
            assert_eq!(Service::from_name(s.name()), Some(s));
        }
    }
}
