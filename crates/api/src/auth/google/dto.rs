use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use zeno_core::model::Role;

use crate::auth::dto::{SignupRole, UserResponse};
use crate::auth::google::service::CompleteInput;
use crate::auth::validation;
use crate::error::{ApiError, FieldError};
use crate::secret::Secret;

/// The ways to sign in this server offers besides an email and a password.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProvidersResponse {
    /// Whether "Continue with Google" can be offered.
    pub google: bool,
}

/// The Google account that can sign in to this one.
#[derive(Debug, Serialize, ToSchema)]
pub struct GoogleConnection {
    /// The address Google last reported for it. May be absent.
    #[schema(format = "email")]
    pub email: Option<String>,
    pub connected_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
}

/// How the signed-in account can be signed in to.
#[derive(Debug, Serialize, ToSchema)]
pub struct ConnectionsResponse {
    /// Whether it has a password. An account made with Google has none until one is set through the emailed reset
    /// link (`POST /v1/auth/forgot-password`).
    pub password: bool,
    pub google: Option<GoogleConnection>,
}

/// The Google sign-up waiting to be finished in this browser.
#[derive(Debug, Serialize, ToSchema)]
pub struct PendingSignupResponse {
    #[schema(format = "email")]
    pub email: String,
    /// The name on the Google account, to start the form with. May be absent.
    pub name: Option<String>,
}

/// Finishes an account Google started: what Google cannot say.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CompleteGoogleSignupRequest {
    /// Shown to others.
    #[schema(min_length = 2, max_length = 80)]
    pub name: String,
    /// Defaults to `student`.
    #[serde(default)]
    pub role: Option<SignupRole>,
    /// The person's statement that they are at least the minimum age (18). Required.
    #[serde(default)]
    pub age_confirmed: bool,
}

impl CompleteGoogleSignupRequest {
    pub fn validate(self) -> Result<CompleteInput, ApiError> {
        let mut errors = Vec::new();
        let name = validation::name(&self.name)
            .map_err(|e| errors.push(e))
            .ok();
        if !self.age_confirmed {
            errors.push(FieldError::new(
                "age_confirmed",
                format!(
                    "You must be at least {} years old to create an account.",
                    validation::MINIMUM_AGE_YEARS
                ),
            ));
        }
        match name {
            Some(name) if errors.is_empty() => Ok(CompleteInput {
                name,
                role: self.role.map_or(Role::Student, Role::from),
            }),
            _ => Err(ApiError::validation(errors)),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GoogleSignupResponse {
    pub user: UserResponse,
    /// Where to go now: a path on the web app.
    pub next: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConnectGoogleRequest {
    /// The account's current password.
    #[schema(value_type = String, format = Password)]
    pub password: Secret,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ConnectGoogleResponse {
    /// Google's sign-in page: send the browser there. It comes back to Settings.
    pub url: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(name: &str, age_confirmed: bool) -> CompleteGoogleSignupRequest {
        CompleteGoogleSignupRequest {
            name: name.into(),
            role: Some(SignupRole::Creator),
            age_confirmed,
        }
    }

    #[test]
    fn an_account_needs_a_name_and_the_age_statement() {
        let input = request("  Asha Rao ", true).validate().unwrap();
        assert_eq!(input.name, "Asha Rao");
        assert_eq!(input.role, Role::Creator);
        let Err(ApiError::Validation(problems)) = request("x", false).validate() else {
            panic!("both are wrong");
        };
        let fields: Vec<_> = problems.iter().map(|p| p.field).collect();
        assert_eq!(fields, ["name", "age_confirmed"]);
        let defaulted = CompleteGoogleSignupRequest {
            name: "Asha Rao".into(),
            role: None,
            age_confirmed: true,
        };
        assert_eq!(defaulted.validate().unwrap().role, Role::Student);
    }
}
