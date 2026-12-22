//! The API described as an OpenAPI 3.1 document.
//!
//! The description is written next to the handlers (`#[utoipa::path]`) and the types
//! (`#[derive(ToSchema)]`), so it is compiled together with them and cannot name a type that no
//! longer exists. What the compiler cannot check, the tests do: `tests/openapi.rs` fails when the
//! committed `docs/openapi.json` is out of date, when a route is missing from the document, and
//! when a real response does not match the schema the document promises for it.
//!
//! The web app generates its types from the committed file (`npm run api:types`), so a change to
//! the API that the web app has not caught up with is a type error, not a surprise in production.
//!
//! Covered so far: authentication, the recordings library, share links (the owner's side and
//! the visitor's), the upload of a recording while it is made, and comments. Other areas are added as the web app starts to use them; `tests/openapi.rs` lists the routes
//! that exist but are not described yet, so none is forgotten.

use serde_json::{json, Value};
use utoipa::openapi::header::Header;
use utoipa::openapi::path::{Operation, PathItem};
use utoipa::openapi::response::ResponseBuilder;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::openapi::{ContentBuilder, ObjectBuilder, Ref, RefOr, Response, Schema, Type};
use utoipa::{Modify, OpenApi};

use crate::auth::cookies::ACCESS_COOKIE;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Zeno API",
        version = "1.0.0",
        description = "Everything the web app, the extension and the studio ask the API.\n\n\
            Errors always look like `{\"error\": {\"code\", \"message\", \"fields\"?}}`; branch on \
            `code`. Browsers send `Origin`, and state-changing requests from any other origin are \
            refused with `403 forbidden_origin`.",
    ),
    paths(
        crate::auth::routes::register,
        crate::auth::routes::verify_email,
        crate::auth::routes::resend_verification,
        crate::auth::routes::login,
        crate::auth::routes::refresh,
        crate::auth::routes::logout,
        crate::auth::routes::forgot_password,
        crate::auth::routes::reset_password,
        crate::auth::routes::me,
        crate::auth::routes::update_me,
        crate::auth::routes::change_password,
        crate::auth::routes::activity,
        crate::auth::google::routes::providers,
        crate::auth::google::routes::connections,
        crate::auth::google::routes::start,
        crate::auth::google::routes::callback,
        crate::auth::google::routes::pending,
        crate::auth::google::routes::complete,
        crate::auth::google::routes::connect,
        crate::auth::google::routes::disconnect,
        crate::recordings::routes::create,
        crate::recordings::routes::list,
        crate::recordings::routes::show,
        crate::recordings::routes::update,
        crate::recordings::routes::remove,
        crate::shares::routes::create,
        crate::shares::routes::list,
        crate::shares::routes::revoke,
        crate::shares::routes::resolve,
        crate::shares::routes::play,
        crate::videos::routes::create_streaming,
        crate::videos::routes::part,
        crate::videos::routes::resume,
        crate::videos::routes::complete,
        crate::comments::routes::list_for_link,
        crate::comments::routes::create,
        crate::comments::routes::list_for_owner,
        crate::comments::routes::remove,
        crate::quota::routes::show,
        crate::plans::routes::show,
        crate::usage::routes::show,
        crate::admin::routes::record_payment,
        crate::privacy::routes::consents,
        crate::privacy::routes::save_consents,
        crate::privacy::routes::export_status,
        crate::privacy::routes::request_export,
        crate::privacy::routes::download_export,
        crate::privacy::routes::request_deletion,
        crate::privacy::routes::deletion_status,
        crate::privacy::routes::confirm_deletion,
        crate::privacy::routes::cancel_deletion,
        crate::workspaces::routes::create,
        crate::workspaces::routes::list,
        crate::workspaces::routes::show,
        crate::workspaces::routes::update,
        crate::workspaces::routes::remove,
        crate::workspaces::routes::set_role,
        crate::workspaces::routes::drop_member,
        crate::workspaces::routes::invite,
        crate::workspaces::routes::list_invites,
        crate::workspaces::routes::revoke_invite,
        crate::workspaces::routes::accept,
        crate::workspaces::routes::team_recordings,
        crate::workspaces::routes::add_rec,
        crate::workspaces::routes::take_out,
        crate::playback::routes::start_video,
        crate::playback::routes::heartbeat,
        crate::playback::routes::collect_events,
        crate::playback::routes::stop,
        crate::analytics::routes::course,
        crate::analytics::routes::playback_quality,
        crate::admin::routes::directory,
        crate::admin::routes::account,
        crate::admin::routes::account_action,
        crate::admin::routes::account_view,
        crate::admin::routes::close_view,
        crate::admin::routes::operations_page,
        crate::admin::routes::order,
        crate::admin::routes::raw_payload,
        crate::admin::routes::take_down,
        crate::admin::routes::retry,
        crate::admin::routes::flag,
        crate::courses::routes::list,
        crate::courses::routes::show,
        crate::enrollments::routes::students,
        crate::enrollments::routes::export_students,
        crate::enrollments::routes::revoke,
        crate::enrollments::routes::extend,
        crate::enrollments::routes::end_sessions,
    ),
    components(schemas(
        crate::auth::dto::RegisterRequest,
        crate::auth::dto::LoginRequest,
        crate::auth::dto::EmailRequest,
        crate::auth::dto::TokenRequest,
        crate::auth::dto::ResetPasswordRequest,
        crate::auth::dto::ChangePasswordRequest,
        crate::auth::dto::UpdateAccountRequest,
        crate::auth::dto::SignupRole,
        crate::auth::dto::MessageResponse,
        crate::auth::dto::UserEnvelope,
        crate::auth::dto::UserResponse,
        crate::auth::dto::ActivityResponse,
        crate::auth::dto::ActivityItem,
        crate::auth::google::dto::ProvidersResponse,
        crate::auth::google::dto::ConnectionsResponse,
        crate::auth::google::dto::GoogleConnection,
        crate::auth::google::dto::PendingSignupResponse,
        crate::auth::google::dto::CompleteGoogleSignupRequest,
        crate::auth::google::dto::GoogleSignupResponse,
        crate::auth::google::dto::ConnectGoogleRequest,
        crate::auth::google::dto::ConnectGoogleResponse,
        crate::error::ErrorBody,
        crate::error::ErrorDetail,
        crate::error::FieldError,
        zeno_core::model::Role,
        crate::recordings::dto::CreateRecordingRequest,
        crate::recordings::dto::UpdateRecordingRequest,
        crate::recordings::dto::RecordingResponse,
        crate::recordings::dto::RecordingEnvelope,
        crate::recordings::dto::RecordingListEnvelope,
        crate::shares::dto::CreateLinkRequest,
        crate::shares::dto::LinkResponse,
        crate::shares::dto::LinkEnvelope,
        crate::shares::dto::LinkListEnvelope,
        crate::shares::dto::ShareView,
        crate::shares::dto::ShareEnvelope,
        crate::shares::dto::PlayRequest,
        crate::shares::dto::SharedWatermark,
        crate::shares::dto::SharedPlayback,
        crate::shares::dto::SharedPlaybackEnvelope,
        crate::videos::dto::CreateStreamingRequest,
        crate::videos::dto::PartRequest,
        crate::videos::dto::CompleteRequest,
        crate::videos::dto::VideoResponse,
        crate::videos::dto::VideoEnvelope,
        crate::videos::dto::PartUrl,
        crate::videos::dto::PartEnvelope,
        crate::videos::dto::UploadResponse,
        crate::videos::dto::CreateVideoResponse,
        crate::comments::dto::CreateCommentRequest,
        crate::comments::dto::CommentAuthor,
        crate::comments::dto::CommentResponse,
        crate::comments::dto::CommentEnvelope,
        crate::comments::dto::CommentListEnvelope,
        crate::quota::dto::StorageUsage,
        crate::quota::dto::StorageEnvelope,
        crate::plans::dto::PlanEnvelope,
        crate::plans::dto::PlanResponse,
        crate::plans::dto::PlanLimits,
        crate::plans::dto::PlanUsage,
        crate::usage::dto::UsageEnvelope,
        crate::usage::dto::UsageResponse,
        crate::usage::dto::UsageDay,
        crate::usage::dto::DeliveryEstimate,
        crate::usage::dto::WatchUsage,
        crate::usage::dto::UsageAlert,
        crate::admin::operations::PaymentRequest,
        crate::workspaces::permissions::WorkspaceRole,
        crate::workspaces::dto::CreateWorkspaceRequest,
        crate::workspaces::dto::UpdateWorkspaceRequest,
        crate::workspaces::dto::ChangeRoleRequest,
        crate::workspaces::dto::CreateInviteRequest,
        crate::workspaces::dto::AcceptInviteRequest,
        crate::workspaces::dto::WorkspaceResponse,
        crate::workspaces::dto::MemberResponse,
        crate::workspaces::dto::InviteResponse,
        crate::workspaces::dto::WorkspaceEnvelope,
        crate::workspaces::dto::WorkspaceListEnvelope,
        crate::workspaces::dto::TeamRecordingResponse,
        crate::workspaces::dto::TeamRecordingListEnvelope,
        crate::playback::routes::PlaybackEnvelope,
        crate::playback::routes::PlaybackResponse,
        crate::playback::routes::WatermarkResponse,
        crate::playback::routes::HeartbeatRequest,
        crate::playback::events::PlaybackEventBatch,
        crate::playback::events::PlaybackEvent,
        crate::playback::events::EventKind,
        crate::analytics::routes::AnalyticsTotals,
        crate::analytics::routes::CourseAnalytics,
        crate::analytics::routes::FinanceDay,
        crate::analytics::routes::LessonAnalytics,
        crate::analytics::routes::PlaybackQuality,
        crate::analytics::routes::QualityMetrics,
        crate::analytics::routes::RetentionDropoff,
        crate::admin::accounts::AdminUser,
        crate::admin::accounts::AdminDirectory,
        crate::admin::accounts::AdminAccount,
        crate::admin::accounts::AccountAction,
        crate::admin::accounts::AccountActionRequest,
        crate::admin::accounts::AccountActionResult,
        crate::admin::accounts::AccountViewGrant,
        crate::admin::accounts::AccountView,
        crate::admin::accounts::AccountViewCourse,
        crate::admin::operations::ConsoleSection,
        crate::admin::operations::ConsolePage,
        crate::admin::operations::ConsoleRow,
        crate::admin::operations::ConsoleOrder,
        crate::admin::operations::ConsoleOrderEvent,
        crate::admin::operations::ConsoleOrderDetail,
        crate::admin::operations::ConsolePayload,
        crate::admin::operations::PayloadSource,
        crate::admin::operations::PayloadRequest,
        crate::admin::operations::FlagRequest,
        crate::admin::routes::AdminReason,
        crate::courses::dto::CourseResponse,
        crate::courses::dto::CourseEnvelope,
        crate::courses::dto::CourseListEnvelope,
        crate::enrollments::dto::EnrollmentEnvelope,
        crate::enrollments::dto::EnrollmentResponse,
        crate::enrollments::dto::StudentsEnvelope,
        crate::enrollments::dto::StudentResponse,
        crate::enrollments::dto::ExtendAccessRequest,
        crate::enrollments::dto::EndSessionsResponse,
        crate::workspaces::dto::WorkspaceDetailEnvelope,
        crate::workspaces::dto::InviteEnvelope,
        crate::workspaces::dto::InviteListEnvelope,
    )),
    modifiers(&SessionCookie, &CommonErrors, &Enums),
    tags(
        (name = "auth", description = "Accounts and sessions."),
        (name = "account", description = "What a signed-in person can see about their own account."),
        (name = "playback", description = "Watching a video you are allowed to see, signed in: starting a viewing, keeping it alive, ending it. (A share link starts its own, under /v1/s.)"),
        (name = "analytics", description = "Course reports for owning creators and aggregate playback quality for admins."),
        (name = "admin", description = "Staff console and audited account and operational controls."),
        (name = "workspaces", description = "Teams: who is in one, what each may do, and the invitations that bring people in."),
        (name = "recordings", description = "A person's library, and the links that share its recordings."),
        (name = "videos", description = "Uploading video. A recording is uploaded while it is made: parts go straight to storage, never through the API."),
        (name = "comments", description = "What people watching a shared recording say about it: comments and reactions pinned to a moment."),
        (name = "share", description = "What anyone holding a share link can do. No account, no cookie."),
    )
)]
pub struct ApiDoc;

/// Sessions are cookies, not bearer tokens: the browser attaches them and the page cannot read them.
struct SessionCookie;

impl Modify for SessionCookie {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "session",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                ACCESS_COOKIE,
                "The access cookie set by sign-in. It lasts minutes; `POST /v1/auth/refresh` renews it.",
            ))),
        );
    }
}

/// What can go wrong on any route, said once here instead of on every handler: a body that is not
/// JSON or not the right JSON, one that is too large, a request from another site, and a bug.
/// A route's own annotation wins when it already lists the status.
struct CommonErrors;

pub const INGRESS_LIMIT_RESPONSE: &str = "IngressRateLimited";

fn error_response(description: &str) -> RefOr<Response> {
    RefOr::T(
        ResponseBuilder::new()
            .description(description)
            .content(
                "application/json",
                ContentBuilder::new()
                    .schema(Some(Ref::from_schema_name("ErrorResponse")))
                    .build(),
            )
            .build(),
    )
}

fn add_common(operation: &mut Operation, state_changing: bool) {
    let mut add = |status: &str, description: &str| {
        operation
            .responses
            .responses
            .entry(status.to_owned())
            .or_insert_with(|| error_response(description));
    };
    add("500", "`internal_error`: our fault; safe to retry.");
    if state_changing {
        add(
            "403",
            "`forbidden_origin`: the request came from a site that is not the web app.",
        );
    }
    if operation.request_body.is_some() {
        add(
            "400",
            "`invalid_request`: the body is not valid JSON for this route.",
        );
        add(
            "422",
            "`invalid_request`: valid JSON, but not the shape this route takes (or an unknown field).",
        );
        add("413", "`payload_too_large`");
        add(
            "415",
            "`unsupported_media_type`: send `Content-Type: application/json`.",
        );
    }
}

impl Modify for CommonErrors {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let response = ResponseBuilder::new()
            .description("The shared per-network route budget was exceeded. Retry after the indicated number of seconds.")
            .header("Retry-After", Header::new(ObjectBuilder::new().schema_type(Type::Integer).build()))
            .content("application/json", ContentBuilder::new().schema(Some(Ref::from_schema_name("ErrorResponse"))).build())
            .build();
        openapi
            .components
            .get_or_insert_with(Default::default)
            .responses
            .insert(INGRESS_LIMIT_RESPONSE.into(), RefOr::T(response));
        for item in openapi.paths.paths.values_mut() {
            let PathItem {
                get,
                put,
                post,
                delete,
                patch,
                ..
            } = item;
            if let Some(operation) = get {
                add_common(operation, false);
                add_ingress_limit(operation);
            }
            for operation in [put, post, delete, patch].into_iter().flatten() {
                add_common(operation, true);
                add_ingress_limit(operation);
            }
        }
    }
}

fn add_ingress_limit(operation: &mut Operation) {
    operation
        .responses
        .responses
        .entry("429".into())
        .or_insert_with(|| RefOr::Ref(Ref::from_response_name(INGRESS_LIMIT_RESPONSE)));
}

/// Fields that hold one of a fixed set of words say which words. The lists come from the constants
/// the validation and the response builders use, so the document cannot name a value the API does
/// not, or leave one out.
struct Enums;

fn restrict(
    openapi: &mut utoipa::openapi::OpenApi,
    schema: &str,
    field: &str,
    values: &[&str],
    nullable: bool,
) {
    let components = openapi.components.as_mut().expect("components exist");
    let Some(RefOr::T(Schema::Object(object))) = components.schemas.get_mut(schema) else {
        panic!("{schema} is not an object schema");
    };
    let Some(RefOr::T(Schema::Object(property))) = object.properties.get_mut(field) else {
        panic!("{schema}.{field} is not a plain property");
    };
    let mut words: Vec<Value> = values.iter().map(|word| json!(word)).collect();
    if nullable {
        words.push(Value::Null);
    }
    property.enum_values = Some(words);
}

impl Modify for Enums {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        use crate::recordings::dto::{SOURCES, STATUSES, VISIBILITIES};
        use crate::shares::dto::LINK_STATES;
        restrict(openapi, "CreateRecordingRequest", "source", SOURCES, false);
        restrict(
            openapi,
            "UpdateRecordingRequest",
            "visibility",
            VISIBILITIES,
            true,
        );
        restrict(openapi, "RecordingResponse", "source", SOURCES, false);
        restrict(
            openapi,
            "RecordingResponse",
            "visibility",
            VISIBILITIES,
            false,
        );
        restrict(openapi, "RecordingResponse", "status", STATUSES, false);
        restrict(openapi, "LinkResponse", "state", LINK_STATES, false);
        restrict(openapi, "ShareView", "status", STATUSES, false);
        restrict(
            openapi,
            "VideoResponse",
            "status",
            crate::videos::dto::VIDEO_STATUSES,
            false,
        );
        {
            use crate::comments::dto::{EMOJIS, KINDS};
            restrict(openapi, "CreateCommentRequest", "kind", KINDS, false);
            restrict(openapi, "CreateCommentRequest", "emoji", EMOJIS, true);
            restrict(openapi, "CommentResponse", "kind", KINDS, false);
            restrict(openapi, "CommentResponse", "emoji", EMOJIS, true);
        }
    }
}

/// The document, as the committed `docs/openapi.json` should read.
pub fn document() -> utoipa::openapi::OpenApi {
    ApiDoc::openapi()
}

/// The same, as pretty JSON with a trailing newline.
pub fn document_json() -> String {
    let mut json = document()
        .to_pretty_json()
        .expect("the OpenAPI document serialises");
    json.push('\n');
    json
}
