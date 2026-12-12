//! Outbound auth mail: verification and password-reset tokens.
//!
//! The settings come from the `mail` row in `_settings`, written from Studio's
//! Server > Mail tab. With SMTP turned off the message is logged at `warn`, without
//! its body: a token in the server's log is a token anyone who can read the log can
//! spend. Set `LAZYPOCK_DEV_LOG_AUTH_MAIL=true` on a development machine to have the
//! body logged too.
//!
//! Sending is blocking (DNS, TCP, TLS), so it runs on the blocking pool. A failure is
//! returned but never echoed to the caller: "we could not mail you" only for the
//! signed-in user asking for their own verification link; a reset request always
//! answers the same way, so the endpoint cannot be used to probe for accounts.

use lazypock_core::{Error, Result};
use lazypock_db::pool::Db;
use lazypock_db::settings::{self, MailSettings};

/// Send one plain-text message.
pub async fn send(db: &Db, to: &str, subject: &str, body: String) -> Result<()> {
    let config = settings::mail(db).await?;
    if !config.smtp_enabled || config.host.trim().is_empty() {
        let body = body_for_log(&body, dev_log_auth_mail());
        tracing::warn!(
            to,
            subject,
            body,
            "SMTP mail is off: auth mail was not sent (LAZYPOCK_DEV_LOG_AUTH_MAIL=true logs it)"
        );
        return Ok(());
    }
    let to = to.to_string();
    let subject = subject.to_string();

    tokio::task::spawn_blocking(move || {
        use lettre::message::Mailbox;
        use lettre::{Message, Transport};

        let sender = parse_address(&config.sender_address, "the sender address")?;
        let mail = Message::builder()
            .from(Mailbox::new(
                (!config.sender_name.is_empty()).then(|| config.sender_name.clone()),
                sender,
            ))
            .to(parse_address(&to, "the recipient")?)
            .subject(subject)
            .body(body)
            .map_err(|e| Error::Internal(format!("could not build the message: {e}")))?;

        let transport = transport(&config)?;
        transport
            .send(&mail)
            .map(|_| ())
            .map_err(|e| Error::Internal(format!("could not send auth mail: {e}")))
    })
    .await
    .map_err(|e| Error::Internal(format!("mail task failed: {e}")))?
}

/// Whether the body may go into the log. A token in a log file is a token whoever
/// reads the log can spend, so it takes an explicit opt-in.
fn body_for_log(body: &str, dev: bool) -> &str {
    if dev { body } else { "<withheld>" }
}

/// `LAZYPOCK_DEV_LOG_AUTH_MAIL`, read each time: it is a development switch and the
/// value is cheap to look up.
pub fn dev_log_auth_mail() -> bool {
    std::env::var("LAZYPOCK_DEV_LOG_AUTH_MAIL")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

/// Port 25 is plaintext: credentials on it are visible to anyone on the path. Only a
/// relay on this machine or a private network is trusted with them.
fn plaintext_relay_ok(host: &str) -> bool {
    let host = host.trim();
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Err(_) => false,
    }
}

fn transport(config: &MailSettings) -> Result<lettre::SmtpTransport> {
    use lettre::SmtpTransport;
    use lettre::transport::smtp::authentication::Credentials;

    // shortcut: TLS by port — 25 is plaintext (a local relay), 465 is implicit TLS,
    // everything else STARTTLS. An explicit choice needs a field in the mail tab.
    if config.port == 25 && !config.username.is_empty() && !plaintext_relay_ok(&config.host) {
        return Err(Error::Config(format!(
            "SMTP on port 25 is plaintext, so a username and password would be sent in \
             the clear to {:?}; use 465 or 587, or a loopback/private relay",
            config.host
        )));
    }
    let mut builder = if config.port == 25 {
        SmtpTransport::builder_dangerous(config.host.as_str()).port(config.port)
    } else if config.port == 465 {
        SmtpTransport::relay(&config.host)
            .map_err(|e| Error::Config(format!("invalid SMTP host: {e}")))?
            .port(config.port)
    } else {
        SmtpTransport::starttls_relay(&config.host)
            .map_err(|e| Error::Config(format!("invalid SMTP host: {e}")))?
            .port(config.port)
    };
    if !config.username.is_empty() {
        builder = builder.credentials(Credentials::new(
            config.username.clone(),
            config.password.clone(),
        ));
    }
    Ok(builder.build())
}

fn parse_address<T: std::str::FromStr>(value: &str, what: &str) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    value
        .parse()
        .map_err(|e| Error::Config(format!("{what} is not a mail address ({value:?}): {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_is_withheld_unless_the_development_switch_is_on() {
        assert_eq!(body_for_log("token abc", false), "<withheld>");
        assert_eq!(body_for_log("token abc", true), "token abc");
    }

    #[test]
    fn credentials_on_a_plaintext_relay_are_refused_off_the_local_network() {
        assert!(!plaintext_relay_ok("smtp.example.test"));
        assert!(!plaintext_relay_ok("203.0.113.9"));
        assert!(plaintext_relay_ok("127.0.0.1"));
        assert!(plaintext_relay_ok("localhost"));
        assert!(plaintext_relay_ok("10.1.2.3"));
        assert!(plaintext_relay_ok("::1"));

        let mut config = MailSettings {
            port: 25,
            host: "smtp.example.test".into(),
            username: "ada".into(),
            password: "hunter2".into(),
            ..Default::default()
        };
        assert!(
            transport(&config).is_err(),
            "port 25 + credentials must be refused"
        );

        config.host = "127.0.0.1".into();
        assert!(
            transport(&config).is_ok(),
            "a local relay may take credentials"
        );

        config.username.clear();
        config.host = "smtp.example.test".into();
        assert!(
            transport(&config).is_ok(),
            "an open relay needs no credentials"
        );
    }
}
