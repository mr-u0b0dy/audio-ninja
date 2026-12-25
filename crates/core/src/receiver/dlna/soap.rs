// SPDX-License-Identifier: Apache-2.0

//! SOAP control requests, answers and faults, and event bodies, seen from
//! the device (UPnP Device Architecture 1.1, §3 and §4).

use crate::sink::dlna::xml::{self, escape, Element};

use super::description::Service;

/// A UPnP action error: its code and description.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault(pub u32, pub &'static str);

pub const INVALID_ACTION: Fault = Fault(401, "Invalid Action");
pub const INVALID_ARGS: Fault = Fault(402, "Invalid Args");
pub const ACTION_FAILED: Fault = Fault(501, "Action Failed");
pub const TRANSITION_NOT_AVAILABLE: Fault = Fault(701, "Transition not available");
pub const TRANSPORT_LOCKED: Fault = Fault(705, "Transport is locked");
pub const SEEK_MODE_NOT_SUPPORTED: Fault = Fault(710, "Seek mode not supported");
pub const ILLEGAL_SEEK_TARGET: Fault = Fault(711, "Illegal seek target");
pub const CONTENT_BUSY: Fault = Fault(715, "Content 'busy'");
pub const RESOURCE_NOT_FOUND: Fault = Fault(716, "Resource not found");
pub const SPEED_NOT_SUPPORTED: Fault = Fault(717, "Play speed not supported");
pub const INVALID_INSTANCE: Fault = Fault(718, "Invalid InstanceID");
/// RenderingControl's and ConnectionManager's own codes for the same idea.
pub const INVALID_INSTANCE_RC: Fault = Fault(702, "Invalid InstanceID");
pub const INVALID_NAME: Fault = Fault(701, "Invalid Name");
pub const INVALID_CONNECTION: Fault = Fault(706, "Invalid connection reference");

/// One control request.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub action: String,
    element: Element,
}

impl Request {
    /// Read a request to `service`: the `SOAPAction` header must name the
    /// service and the action in the body.
    pub fn parse(service: Service, soap_action: &str, body: &str) -> Result<Self, Fault> {
        let (kind, action) = soap_action
            .trim()
            .trim_matches('"')
            .rsplit_once('#')
            .ok_or(INVALID_ACTION)?;
        if kind != service.service_type() {
            return Err(INVALID_ACTION);
        }
        let doc = xml::parse(body).map_err(|_| INVALID_ARGS)?;
        let element = doc
            .find("Body")
            .and_then(|b| b.elements().next())
            .filter(|e| e.name == action)
            .cloned()
            .ok_or(INVALID_ACTION)?;
        Ok(Self {
            action: action.to_string(),
            element,
        })
    }

    /// An argument's text; missing is an error, empty is not.
    pub fn arg(&self, name: &str) -> Result<String, Fault> {
        self.element
            .child(name)
            .map(Element::text)
            .ok_or(INVALID_ARGS)
    }
}

const ENVELOPE: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>";
const ENVELOPE_END: &str = "</s:Body></s:Envelope>";

/// The answer to `action`, its out arguments in order.
pub fn response(service: Service, action: &str, args: &[(&str, String)]) -> String {
    let mut out = format!(
        "{ENVELOPE}<u:{action}Response xmlns:u=\"{}\">",
        service.service_type()
    );
    for (name, value) in args {
        out.push_str(&format!("<{name}>{}</{name}>", escape(value)));
    }
    out.push_str(&format!("</u:{action}Response>{ENVELOPE_END}"));
    out
}

/// The body of an HTTP 500 answer.
pub fn fault(f: &Fault) -> String {
    format!(
        "{ENVELOPE}<s:Fault><faultcode>s:Client</faultcode><faultstring>UPnPError</faultstring>\
<detail><UPnPError xmlns=\"urn:schemas-upnp-org:control-1-0\"><errorCode>{}</errorCode>\
<errorDescription>{}</errorDescription></UPnPError></detail></s:Fault>{ENVELOPE_END}",
        f.0,
        escape(f.1)
    )
}

/// A `NOTIFY` body carrying state variables.
pub fn property_set(vars: &[(&str, String)]) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<e:propertyset xmlns:e=\"urn:schemas-upnp-org:event-1-0\">",
    );
    for (name, value) in vars {
        out.push_str(&format!(
            "<e:property><{name}>{}</{name}></e:property>",
            escape(value)
        ));
    }
    out.push_str("</e:propertyset>");
    out
}

/// The `LastChange` document AVTransport and RenderingControl event.
pub fn last_change(service: Service, vars: &[(&str, String)]) -> String {
    let ns = match service {
        Service::RenderingControl => "urn:schemas-upnp-org:metadata-1-0/RCS/",
        _ => "urn:schemas-upnp-org:metadata-1-0/AVT/",
    };
    let mut out = format!("<Event xmlns=\"{ns}\"><InstanceID val=\"0\">");
    for (name, value) in vars {
        let channel = match *name {
            "Volume" | "Mute" => " channel=\"Master\"",
            _ => "",
        };
        out.push_str(&format!("<{name}{channel} val=\"{}\"/>", escape(value)));
    }
    out.push_str("</InstanceID></Event>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sink::dlna::http::soap_envelope;

    const AVT: &str = "urn:schemas-upnp-org:service:AVTransport:1";

    #[test]
    fn test_reads_what_our_own_client_sends() {
        let body = soap_envelope(
            AVT,
            "SetAVTransportURI",
            &[
                ("InstanceID", "0"),
                ("CurrentURI", "http://x/a?b=1&c=2"),
                ("CurrentURIMetaData", ""),
            ],
        );
        let r = Request::parse(
            Service::AvTransport,
            &format!("\"{AVT}#SetAVTransportURI\""),
            &body,
        )
        .unwrap();
        assert_eq!(r.action, "SetAVTransportURI");
        assert_eq!(r.arg("CurrentURI").unwrap(), "http://x/a?b=1&c=2");
        assert_eq!(r.arg("CurrentURIMetaData").unwrap(), "");
        assert_eq!(r.arg("Other"), Err(INVALID_ARGS));
    }

    #[test]
    fn test_refuses_mismatches() {
        let body = soap_envelope(AVT, "Play", &[("InstanceID", "0")]);
        let parse = |header: &str, body: &str| Request::parse(Service::AvTransport, header, body);
        // Unquoted headers are common.
        assert!(parse(&format!("{AVT}#Play"), &body).is_ok());
        assert_eq!(parse(&format!("{AVT}#Stop"), &body), Err(INVALID_ACTION));
        assert_eq!(parse("", &body), Err(INVALID_ACTION));
        assert_eq!(
            parse(
                "urn:schemas-upnp-org:service:RenderingControl:1#Play",
                &body
            ),
            Err(INVALID_ACTION)
        );
        assert_eq!(parse(&format!("{AVT}#Play"), "<x"), Err(INVALID_ARGS));
    }

    #[test]
    fn test_answers_are_well_formed() {
        let doc = xml::parse(&response(
            Service::AvTransport,
            "GetMediaInfo",
            &[("CurrentURI", "http://x/?a=1&b=<2>".into())],
        ))
        .unwrap();
        let r = doc.find("GetMediaInfoResponse").unwrap();
        assert_eq!(
            r.child_text("CurrentURI").as_deref(),
            Some("http://x/?a=1&b=<2>")
        );
        let doc = xml::parse(&fault(&CONTENT_BUSY)).unwrap();
        let e = doc.find("UPnPError").unwrap();
        assert_eq!(e.child_text("errorCode").as_deref(), Some("715"));

        let change = last_change(
            Service::RenderingControl,
            &[("Volume", "40".into()), ("Mute", "0".into())],
        );
        let doc = xml::parse(&property_set(&[("LastChange", change)])).unwrap();
        let inner = xml::parse(&doc.find("LastChange").unwrap().text()).unwrap();
        let v = inner.find("Volume").unwrap();
        assert_eq!(
            (v.attr("channel"), v.attr("val")),
            (Some("Master"), Some("40"))
        );
    }
}
