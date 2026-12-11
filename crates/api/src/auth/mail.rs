//! Outbound auth mail: verification and password-reset tokens.
//!
//! The settings come from the `mail` row in `_settings`, written from Studio's
//! Server > Mail tab. With SMTP turned off the message is logged at `warn`: that
//! is a development setup — the token is in the server's log, and nobody else's.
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
        tracing::warn!(
            to,
            subject,
            body = %body,
            "SMTP mail is off: auth mail was logged, not sent"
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

fn transport(config: &MailSettings) -> Result<lettre::SmtpTransport> {
    use lettre::SmtpTransport;
    use lettre::transport::smtp::authentication::Credentials;

    // shortcut: TLS by port — 25 is plaintext (a local relay), 465 is implicit TLS,
    // everything else STARTTLS. An explicit choice needs a field in the mail tab.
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
