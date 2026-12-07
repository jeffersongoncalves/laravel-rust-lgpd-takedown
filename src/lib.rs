//! Notice and takedown for children and adolescents (ECA Digital, Lei 15.211/2025, arts. 27 to
//! 30) for Laravel for Rust: notices must identify the reporter; apparent exploitation, sexual
//! abuse, kidnapping or grooming is taken down at once and owes a report to the authorities;
//! removed content is hidden but kept as evidence for a retention period; the author can appeal
//! and get it restored; reporters with many rejected notices are flagged.
//!
//! Reportable content is declared by table: taking it down sets a "hidden at" column, restoring
//! clears it.

use std::marker::PhantomData;

use laravel::auth::Authenticatable;
use laravel::config::{Config, Env};
use laravel::console::clap;
use laravel::container::Registrar;
use laravel::db::{self, Values, col};
use laravel::foundation::ServiceProvider;
use laravel::http::{IntoResponse, Json, Request, Response};
use laravel::model::{create, model, update};
use laravel::time::{Span, Timestamp, ToSpan, tz::TimeZone};
use laravel_rust_privacy::Subject;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportCategory {
    SexualExploitation,
    SexualAbuse,
    Kidnapping,
    Grooming,
    Violence,
    SelfHarm,
    Bullying,
    Gambling,
    PredatoryAdvertising,
    Other,
}

impl ReportCategory {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SexualExploitation => "sexual_exploitation",
            Self::SexualAbuse => "sexual_abuse",
            Self::Kidnapping => "kidnapping",
            Self::Grooming => "grooming",
            Self::Violence => "violence",
            Self::SelfHarm => "self_harm",
            Self::Bullying => "bullying",
            Self::Gambling => "gambling",
            Self::PredatoryAdvertising => "predatory_advertising",
            Self::Other => "other",
        }
    }

    /// Remove and report to the authorities (Lei 15.211/2025, art. 27; Decreto 12.880/2026, arts. 36 and 37).
    #[must_use]
    pub fn is_grave(self) -> bool {
        matches!(
            self,
            Self::SexualExploitation | Self::SexualAbuse | Self::Kidnapping | Self::Grooming
        )
    }

    const GRAVE: [&'static str; 4] = [
        "sexual_exploitation",
        "sexual_abuse",
        "kidnapping",
        "grooming",
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReporterRole {
    Victim,
    /// Parent, guardian or legal representative of the victim.
    Representative,
    PublicProsecutor,
    /// Entity that defends the rights of children and adolescents.
    Entity,
    User,
}

impl ReporterRole {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Victim => "victim",
            Self::Representative => "representative",
            Self::PublicProsecutor => "public_prosecutor",
            Self::Entity => "entity",
            Self::User => "user",
        }
    }

    /// Notices that oblige removal without a court order (art. 29).
    #[must_use]
    pub fn bypasses_court_order(self) -> bool {
        self != Self::User
    }
}

pub const OPEN: &str = "open";
pub const REMOVED: &str = "removed";
pub const REJECTED: &str = "rejected";

#[model(table = "lgpd_content_reports")]
pub struct ContentReport {
    pub id: i64,
    pub content_type: String,
    pub content_id: String,
    pub reporter_type: Option<String>,
    pub reporter_id: Option<String>,
    pub reporter_name: String,
    pub reporter_email: String,
    pub reporter_role: String,
    pub category: String,
    pub description: Option<String>,
    pub reporter_flagged: bool,
    /// [`OPEN`], [`REMOVED`] or [`REJECTED`].
    pub status: String,
    pub decision: Option<String>,
    pub automated: bool,
    pub decided_at: Option<Timestamp>,
    pub authority_reported_at: Option<Timestamp>,
    pub authority_protocol: Option<String>,
    pub retain_until: Option<Timestamp>,
    pub author_notified_at: Option<Timestamp>,
    pub appeal_until: Option<Timestamp>,
    pub appeal: Option<String>,
    pub appealed_at: Option<Timestamp>,
    pub appeal_decision: Option<String>,
    pub appeal_decided_at: Option<Timestamp>,
    pub restored_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ContentReport {
    #[must_use]
    pub fn is_grave(&self) -> bool {
        ReportCategory::GRAVE.contains(&self.category.as_str())
    }

    #[must_use]
    pub fn owes_authority_report(&self) -> bool {
        self.is_grave() && self.status == REMOVED && self.authority_reported_at.is_none()
    }

    #[must_use]
    pub fn can_appeal(&self) -> bool {
        self.status == REMOVED
            && self.appealed_at.is_none()
            && self
                .appeal_until
                .is_none_or(|until| until > Timestamp::now())
    }

    #[must_use]
    pub fn awaits_appeal_decision(&self) -> bool {
        self.appealed_at.is_some() && self.appeal_decided_at.is_none()
    }
}

/// Content users can report, stored in `table`: taking it down sets `hidden_at` to now, restoring
/// clears it. `author` names the column holding the author's id, to tell them (art. 30).
#[derive(Debug, Clone)]
pub struct Reportable {
    pub table: String,
    pub key: String,
    pub hidden_at: String,
    pub author: Option<String>,
}

impl Reportable {
    #[must_use]
    pub fn new(table: impl Into<String>, hidden_at: impl Into<String>) -> Self {
        Self {
            table: table.into(),
            key: "id".into(),
            hidden_at: hidden_at.into(),
            author: None,
        }
    }

    #[must_use]
    pub fn key(mut self, column: impl Into<String>) -> Self {
        self.key = column.into();
        self
    }

    #[must_use]
    pub fn author(mut self, column: impl Into<String>) -> Self {
        self.author = Some(column.into());
        self
    }

    fn row(&self, id: &str) -> db::Condition {
        match id.parse::<i64>() {
            Ok(number) => col(self.key.as_str()).eq(number),
            Err(_) => col(self.key.as_str()).eq(id),
        }
    }

    async fn set_hidden(&self, id: &str, at: Option<Timestamp>) -> laravel::Result<()> {
        db::table(self.table.as_str())
            .filter(self.row(id))
            .update(Values::new().set(self.hidden_at.as_str(), at))
            .await?;
        Ok(())
    }
}

/// Package config.
#[derive(Debug, Clone)]
pub struct TakedownConfig {
    /// Reportable content, by type name (`post`, `comment`...).
    pub reportables: Vec<(String, Reportable)>,
    /// `LGPD_TAKEDOWN_REMOVE_GRAVE_IMMEDIATELY`, default true.
    pub remove_grave_immediately: bool,
    /// Evidence kept after removal (Marco Civil, art. 27, §§ 2 and 3), default 6 months.
    pub retention: Span,
    /// Time the author has to appeal (art. 30), default 30 days.
    pub appeal_window: Span,
    /// Reporters with `abuse_rejected` rejected notices within `abuse_within` are flagged.
    pub abuse_rejected: i64,
    pub abuse_within: Span,
    /// `LGPD_TAKEDOWN_ROUTE`: path of the public notice endpoint; unset = no endpoint.
    pub route: Option<String>,
}

fn config() -> TakedownConfig {
    laravel::config::config()
        .section::<TakedownConfig>()
        .clone()
}

fn reportable(kind: &str) -> laravel::Result<Reportable> {
    config()
        .reportables
        .into_iter()
        .find(|(name, _)| name == kind)
        .map(|(_, reportable)| reportable)
        .ok_or_else(|| laravel::abort_with(404, format!("[{kind}] is not reportable content.")))
}

fn later(span: Span) -> laravel::Result<Timestamp> {
    Ok(Timestamp::now()
        .to_zoned_datetime(TimeZone::UTC)
        .checked_add(span)?
        .timestamp())
}

// ponytail: shape check only (one @, a dotted domain); deliverability is the app's job.
fn valid_email(email: &str) -> bool {
    let mut parts = email.split('@');
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(user), Some(domain), None) if !user.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
    )
}

/// A notice. `content` is a reportable type name and the content's id.
#[derive(Debug, Clone)]
pub struct Notice {
    pub content: Subject,
    pub name: String,
    pub email: String,
    pub role: ReporterRole,
    pub category: ReportCategory,
    pub description: Option<String>,
    /// The logged-in user who sent it, if any.
    pub reporter: Option<Subject>,
}

/// Record a notice. Grave categories are removed at once (unless disabled).
///
/// # Errors
///
/// `422` without a name or a valid email (art. 29, § 2); `404` for an unknown content type or a
/// missing content; query errors.
pub async fn report(notice: Notice) -> laravel::Result<ContentReport> {
    let email = notice.email.trim().to_lowercase();
    if notice.name.trim().is_empty() || !valid_email(&email) {
        return Err(laravel::abort_with(
            422,
            "Notices must identify the reporter (Lei 15.211/2025, art. 29, § 2).",
        ));
    }
    let content = reportable(&notice.content.kind)?;
    if !db::table(content.table.as_str())
        .filter(content.row(&notice.content.id))
        .exists()
        .await?
    {
        return Err(laravel::abort_with(404, "Content not found."));
    }
    let mut report = create!(ContentReport {
        content_type: notice.content.kind,
        content_id: notice.content.id,
        reporter_type: notice.reporter.as_ref().map(|r| r.kind.clone()),
        reporter_id: notice.reporter.map(|r| r.id),
        reporter_name: notice.name.trim().to_owned(),
        reporter_email: email.clone(),
        reporter_role: notice.role.as_str(),
        category: notice.category.as_str(),
        description: notice.description,
        reporter_flagged: is_abusive_reporter(&email).await?,
        status: OPEN,
        decision: None::<String>,
        automated: false,
        decided_at: None::<Timestamp>,
        authority_reported_at: None::<Timestamp>,
        authority_protocol: None::<String>,
        retain_until: None::<Timestamp>,
        author_notified_at: None::<Timestamp>,
        appeal_until: None::<Timestamp>,
        appeal: None::<String>,
        appealed_at: None::<Timestamp>,
        appeal_decision: None::<String>,
        appeal_decided_at: None::<Timestamp>,
        restored_at: None::<Timestamp>,
    })
    .await?;
    if notice.category.is_grave() && config().remove_grave_immediately {
        remove(
            &mut report,
            "Removed when reported: apparent violation under Lei 15.211/2025, art. 27.",
            true,
        )
        .await?;
    }
    Ok(report)
}

fn ensure_open(report: &ContentReport) -> laravel::Result<()> {
    if report.status == OPEN {
        Ok(())
    } else {
        Err(laravel::Error::msg("This notice was already decided."))
    }
}

/// Take the content down (hidden, kept as evidence until `retain_until`); the author may appeal
/// until `appeal_until`.
///
/// # Errors
///
/// When the notice was already decided, or a query fails.
pub async fn remove(
    report: &mut ContentReport,
    decision: &str,
    automated: bool,
) -> laravel::Result<()> {
    ensure_open(report)?;
    let config = config();
    if let Ok(content) = reportable(&report.content_type) {
        content
            .set_hidden(&report.content_id, Some(Timestamp::now()))
            .await?;
    }
    update!(report {
        status: REMOVED.to_owned(),
        decision: Some(decision.to_owned()),
        automated: automated,
        decided_at: Some(Timestamp::now()),
        retain_until: Some(later(config.retention)?),
        appeal_until: Some(later(config.appeal_window)?),
    })
    .await
}

/// Keep the content up.
///
/// # Errors
///
/// When the notice was already decided, or the update fails.
pub async fn reject(
    report: &mut ContentReport,
    decision: &str,
    automated: bool,
) -> laravel::Result<()> {
    ensure_open(report)?;
    update!(report {
        status: REJECTED.to_owned(),
        decision: Some(decision.to_owned()),
        automated: automated,
        decided_at: Some(Timestamp::now()),
    })
    .await
}

/// # Errors
///
/// When the update fails.
pub async fn reported_to_authority(
    report: &mut ContentReport,
    protocol: Option<&str>,
) -> laravel::Result<()> {
    update!(report {
        authority_reported_at: Some(Timestamp::now()),
        authority_protocol: protocol.map(str::to_owned),
    })
    .await
}

/// # Errors
///
/// When the update fails.
pub async fn author_notified(report: &mut ContentReport) -> laravel::Result<()> {
    update!(report {
        author_notified_at: Some(Timestamp::now())
    })
    .await
}

/// The author's id, from the content's `author` column, to tell them about the removal.
///
/// # Errors
///
/// When the query fails.
pub async fn author(report: &ContentReport) -> laravel::Result<Option<String>> {
    let content = reportable(&report.content_type)?;
    let Some(column) = &content.author else {
        return Ok(None);
    };
    let row: Option<laravel_rust_privacy::Record> = db::table(content.table.as_str())
        .select([column.as_str()])
        .filter(content.row(&report.content_id))
        .first()
        .await?;
    Ok(row.and_then(|row| match row.0.get(column) {
        Some(Value::String(id)) => Some(id.clone()),
        Some(Value::Number(id)) => Some(id.to_string()),
        _ => None,
    }))
}

/// The author appeals the removal (art. 30).
///
/// # Errors
///
/// When it wasn't removed, was already appealed or the window closed; or the update fails.
pub async fn appeal(report: &mut ContentReport, text: &str) -> laravel::Result<()> {
    if !report.can_appeal() {
        return Err(laravel::Error::msg(
            "This removal cannot be appealed: it was not removed, was already appealed or the window closed.",
        ));
    }
    update!(report {
        appeal: Some(text.to_owned()),
        appealed_at: Some(Timestamp::now())
    })
    .await
}

/// Decide the appeal; `restore` puts the content back online.
///
/// # Errors
///
/// Without an appeal waiting for a decision, or when a query fails.
pub async fn decide_appeal(
    report: &mut ContentReport,
    restore: bool,
    decision: &str,
) -> laravel::Result<()> {
    if !report.awaits_appeal_decision() {
        return Err(laravel::Error::msg(
            "There is no appeal waiting for a decision.",
        ));
    }
    if restore && let Ok(content) = reportable(&report.content_type) {
        content.set_hidden(&report.content_id, None).await?;
    }
    update!(report {
        appeal_decision: Some(decision.to_owned()),
        appeal_decided_at: Some(Timestamp::now()),
        restored_at: restore.then(Timestamp::now),
    })
    .await
}

/// Keep the evidence longer (a court or authority asked).
///
/// # Errors
///
/// When the update fails.
pub async fn extend_retention(report: &mut ContentReport, until: Timestamp) -> laravel::Result<()> {
    update!(report {
        retain_until: Some(until)
    })
    .await
}

/// `abuse_rejected` or more rejected notices within `abuse_within`.
///
/// # Errors
///
/// When the query fails.
pub async fn is_abusive_reporter(email: &str) -> laravel::Result<bool> {
    let config = config();
    let since = Timestamp::now()
        .to_zoned_datetime(TimeZone::UTC)
        .checked_sub(config.abuse_within)?
        .timestamp();
    let rejected = ContentReport::query()
        .filter(
            ContentReport::reporter_email.eq(email.trim().to_lowercase())
                & ContentReport::status.eq(REJECTED)
                & col("decided_at").ge(since),
        )
        .count()
        .await?;
    Ok(i64::try_from(rejected).unwrap_or(i64::MAX) >= config.abuse_rejected)
}

/// # Errors
///
/// When the query fails.
pub async fn open_reports() -> laravel::Result<Vec<ContentReport>> {
    ContentReport::query()
        .filter(ContentReport::status.eq(OPEN))
        .order_by(ContentReport::id.asc())
        .get()
        .await
}

/// Removed grave content not reported to the authorities yet.
///
/// # Errors
///
/// When the query fails.
pub async fn owing_authority_report() -> laravel::Result<Vec<ContentReport>> {
    ContentReport::query()
        .filter(
            ContentReport::status.eq(REMOVED)
                & ContentReport::category.is_in(ReportCategory::GRAVE.to_vec())
                & col("authority_reported_at").is_null(),
        )
        .order_by(ContentReport::id.asc())
        .get()
        .await
}

/// # Errors
///
/// When the query fails.
pub async fn awaiting_appeal_decision() -> laravel::Result<Vec<ContentReport>> {
    ContentReport::query()
        .filter(col("appealed_at").is_not_null() & col("appeal_decided_at").is_null())
        .order_by(ContentReport::appealed_at.asc())
        .get()
        .await
}

/// Delete notices past `retain_until`, unless an appeal is still undecided. Returns how many.
///
/// # Errors
///
/// When the delete fails.
pub async fn prune() -> laravel::Result<u64> {
    ContentReport::query()
        .filter(
            col("retain_until").is_not_null()
                & col("retain_until").le(Timestamp::now())
                & db::any([
                    col("appealed_at").is_null(),
                    col("appeal_decided_at").is_not_null(),
                ]),
        )
        .delete()
        .await
}

/// What the endpoint takes.
#[derive(Debug, Deserialize)]
pub struct NoticeForm {
    pub r#type: String,
    pub id: Value,
    pub name: String,
    pub email: String,
    pub role: ReporterRole,
    pub category: ReportCategory,
    pub description: Option<String>,
}

/// `POST` public notice channel (arts. 28 and 29, § 3): `{type, id, name, email, role,
/// category, description?}` → `201 {"id", "status"}`.
///
/// # Errors
///
/// `422` for a bad body or reporter, `404` for unknown content, `413` over 16 KB.
pub async fn store_notice<U: Authenticatable>(request: Request) -> laravel::Result<Response> {
    let reporter = request.user::<U>().await?.as_ref().map(Subject::of);
    let body = laravel::axum::body::to_bytes(request.into_http().into_body(), 16 * 1024)
        .await
        .map_err(|_| laravel::abort(413))?;
    let form: NoticeForm = serde_json::from_slice(&body)
        .map_err(|error| laravel::abort_with(422, error.to_string()))?;
    if form.name.len() > 255
        || form.email.len() > 255
        || form.description.as_ref().is_some_and(|d| d.len() > 5000)
    {
        return Err(laravel::abort_with(422, "A field is too long."));
    }
    let id = match &form.id {
        Value::String(id) => id.clone(),
        Value::Number(id) => id.to_string(),
        _ => return Err(laravel::abort_with(422, "The id is required.")),
    };
    let report = report(Notice {
        content: Subject::new(form.r#type, id),
        name: form.name,
        email: form.email,
        role: form.role,
        category: form.category,
        description: form.description,
        reporter,
    })
    .await?;
    let mut response = Json(json!({ "id": report.id, "status": report.status })).into_response();
    *response.status_mut() = laravel::http::StatusCode::CREATED;
    Ok(response)
}

fn row(report: &ContentReport) -> Value {
    json!({
        "id": report.id,
        "category": report.category,
        "content": format!("{}#{}", report.content_type, report.content_id),
        "reported_at": report.created_at.to_string(),
    })
}

/// `lgpd:takedown [--json]`: open notices, authority reports pending, appeals awaiting a decision.
#[derive(clap::Parser)]
#[command(
    name = "lgpd:takedown",
    about = "List open notices, pending authority reports and appeals"
)]
pub struct TakedownCommand {
    #[arg(long)]
    json: bool,
}

#[laravel::console::command]
impl TakedownCommand {
    async fn handle(self) -> laravel::Result<()> {
        let sections = [
            ("open", open_reports().await?),
            ("authority_report_pending", owing_authority_report().await?),
            ("appeals", awaiting_appeal_decision().await?),
        ];
        if self.json {
            let map: serde_json::Map<String, Value> = sections
                .iter()
                .map(|(name, reports)| {
                    (
                        (*name).to_owned(),
                        Value::Array(reports.iter().map(row).collect()),
                    )
                })
                .collect();
            println!("{:#}", Value::Object(map));
            return Ok(());
        }
        for (name, reports) in &sections {
            println!("{name}: {}", reports.len());
            for report in reports {
                println!(
                    "  #{} {} {}#{}",
                    report.id, report.category, report.content_type, report.content_id
                );
            }
        }
        Ok(())
    }
}

/// `lgpd:takedown-prune`.
#[derive(clap::Parser)]
#[command(
    name = "lgpd:takedown-prune",
    about = "Delete notices past their evidence retention"
)]
pub struct PruneCommand;

#[laravel::console::command]
impl PruneCommand {
    async fn handle(self) -> laravel::Result<()> {
        println!("{} notice(s) deleted.", prune().await?);
        Ok(())
    }
}

/// Registers the migration, both commands, a daily prune and, with `LGPD_TAKEDOWN_ROUTE`, the
/// public notice endpoint (web group) for the app's user type `U`.
pub struct LgpdTakedownServiceProvider<U> {
    reportables: Vec<(String, Reportable)>,
    user: PhantomData<fn() -> U>,
}

impl<U> LgpdTakedownServiceProvider<U> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            reportables: Vec::new(),
            user: PhantomData,
        }
    }

    /// `.reportable("post", Reportable::new("posts", "taken_down_at").author("user_id"))`
    #[must_use]
    pub fn reportable(mut self, kind: impl Into<String>, content: Reportable) -> Self {
        self.reportables.push((kind.into(), content));
        self
    }
}

impl<U> Default for LgpdTakedownServiceProvider<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U: Authenticatable> ServiceProvider for LgpdTakedownServiceProvider<U> {
    fn config(&self, config: &mut Config, env: &Env) {
        config.set(TakedownConfig {
            reportables: self.reportables.clone(),
            remove_grave_immediately: env
                .get("LGPD_TAKEDOWN_REMOVE_GRAVE_IMMEDIATELY")
                .unwrap_or(true),
            retention: 6.months(),
            appeal_window: 30.days(),
            abuse_rejected: 5,
            abuse_within: 30.days(),
            route: env
                .get::<String>("LGPD_TAKEDOWN_ROUTE")
                .filter(|path| !path.is_empty()),
        });
    }

    fn register(&self, app: &mut Registrar) {
        app.migrations().add(migrations());
        app.commands().add::<TakedownCommand>();
        app.commands().add::<PruneCommand>();
        app.schedule()
            .call(async || {
                prune().await?;
                Ok(())
            })
            .name("lgpd:takedown-prune")
            .daily();
        if let Some(path) = app.config().section::<TakedownConfig>().route.clone() {
            let path = format!("/{}", path.trim_matches('/'));
            app.routing().web(move |route| {
                route.post(&path, store_notice::<U>);
            });
        }
    }
}

laravel::db::migrations!(fn migrations = "database/migrations");
