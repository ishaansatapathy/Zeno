use chrono::{DateTime, Utc};

use crate::mail::OutgoingEmail;

/// Plain text, no link: there is no page to pay on yet, so the message says what has happened and what has not.
fn day(at: DateTime<Utc>) -> String {
    at.format("%-d %B %Y").to_string()
}

/// A name a person typed, kept to one line so it cannot add to the subject or the layout.
fn one_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

pub fn payment_due(
    to: &str,
    name: &str,
    plan: &str,
    ended: DateTime<Utc>,
    grace_days: i32,
) -> OutgoingEmail {
    let (name, plan) = (one_line(name), one_line(plan));
    OutgoingEmail {
        to: to.to_owned(),
        subject: format!("Your Zeno {plan} plan needs a payment"),
        text: format!(
            "Hi {name},\n\nThe period you paid for on the {plan} plan ended on {}.\n\nNothing has changed for you or your viewers. You have {grace_days} days to pay before new uploads and invitations are paused. Everything you already have stays exactly where it is, and your students can keep watching either way.\n\nTo pay, reply to this message or contact the Zeno team.\n",
            day(ended),
        ),
    }
}

pub fn access_restricted(to: &str, name: &str, plan: &str, ended: DateTime<Utc>) -> OutgoingEmail {
    let (name, plan) = (one_line(name), one_line(plan));
    OutgoingEmail {
        to: to.to_owned(),
        subject: format!("New uploads on your Zeno {plan} plan are paused"),
        text: format!(
            "Hi {name},\n\nThe period you paid for on the {plan} plan ended on {}, and the payment has not reached us, so you cannot add new videos, recordings or workspace members for now.\n\nNothing has been removed. Your courses, videos and members are as you left them, and your students can still watch. As soon as the payment is recorded, everything is available again.\n\nTo pay, reply to this message or contact the Zeno team.\n",
            day(ended),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_reminder_says_what_stays_and_how_long() {
        let ended = Utc.with_ymd_and_hms(2026, 12, 3, 5, 0, 0).unwrap();
        let mail = payment_due("a@x.in", "Asha", "Pro", ended, 7);
        assert_eq!(mail.subject, "Your Zeno Pro plan needs a payment");
        assert!(mail.text.contains("3 December 2026") && mail.text.contains("7 days"));
        assert!(mail.text.contains("students can keep watching"));
    }

    #[test]
    fn the_restriction_notice_promises_nothing_was_removed() {
        let ended = Utc.with_ymd_and_hms(2026, 12, 3, 5, 0, 0).unwrap();
        let mail = access_restricted("a@x.in", "Asha", "Pro", ended);
        assert!(mail.text.contains("Nothing has been removed"));
        assert!(mail.text.contains("students can still watch"));
    }

    #[test]
    fn a_typed_name_cannot_add_to_the_subject_or_the_layout() {
        let ended = Utc.with_ymd_and_hms(2026, 12, 3, 5, 0, 0).unwrap();
        let mail = payment_due("a@x.in", "Asha\r\nBcc: x@y.z", "Pro\nplan", ended, 7);
        assert!(!mail.subject.contains(['\r', '\n']), "{:?}", mail.subject);
        assert!(!mail.text.contains("\r\nBcc"), "{:?}", mail.text);
    }
}
