//! Outbound auth mail: verification and password-reset tokens.
//!
//! Two modes, chosen by configuration:
//! - `LAZYPOCK_SMTP_URL` set: the message is sent over SMTP (TLS per the URL scheme).
//! - unset: the message is logged at `warn`. That is a development setup — the token
//!   is in the server's log, and nobody else's.
//!
//! Sending is blocking (DNS, TCP, TLS), so it runs on the blocking pool. A failure is
//! returned but never echoed to the caller: "we could not mail you" only for the
//! signed-in user asking for their own verification link; a reset request always
//! answers the same way, so the endpoint cannot be used to probe for accounts.

use lazypock_core::{AuthConfig, Error, Result};

/// Send one plain-text message.
pub async fn send(config: &AuthConfig, to: &str, subject: &str, body: String) -> Result<()> {
    let Some(url) = config.smtp_url.clone() else {
        tracing::warn!(
            to,
            subject,
            body = %body,
            "LAZYPOCK_SMTP_URL is not set: auth mail was logged, not sent"
        );
        return Ok(());
    };
    let from = config.mail_from.clone();
    let to = to.to_string();
    let subject = subject.to_string();

    tokio::task::spawn_blocking(move || {
        use lettre::message::Mailbox;
        use lettre::{Message, Transport};

        let mail = Message::builder()
            .from(parse_address::<Mailbox>(&from, "LAZYPOCK_MAIL_FROM")?)
            .to(parse_address::<Mailbox>(&to, "the recipient")?)
            .subject(subject)
            .body(body)
            .map_err(|e| Error::Internal(format!("could not build the message: {e}")))?;

        let transport = lettre::SmtpTransport::from_url(&url)
            .map_err(|e| Error::Config(format!("invalid LAZYPOCK_SMTP_URL: {e}")))?
            .build();
        transport
            .send(&mail)
            .map(|_| ())
            .map_err(|e| Error::Internal(format!("could not send auth mail: {e}")))
    })
    .await
    .map_err(|e| Error::Internal(format!("mail task failed: {e}")))?
}

fn parse_address<T: std::str::FromStr>(value: &str, what: &str) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    value
        .parse()
        .map_err(|e| Error::Config(format!("{what} is not a mail address ({value:?}): {e}")))
}
