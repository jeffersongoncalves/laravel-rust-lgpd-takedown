use laravel::auth::{Authenticatable, RememberToken};
use laravel::config::Env;
use laravel::db::{self, col, values};
use laravel::model::{self, model};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel_rust_lgpd_takedown::{
    ContentReport, LgpdTakedownServiceProvider, Notice, ReportCategory, Reportable, ReporterRole,
    appeal, author, awaiting_appeal_decision, decide_appeal, is_abusive_reporter,
    owing_authority_report, reject, remove, report, reported_to_authority,
};
use laravel_rust_privacy::Subject;
use serde_json::{Value, json};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: i64,
    pub email: String,
    #[serde(skip)]
    pub password: Option<laravel::hash::PasswordHash>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
}

fn app() -> Application {
    Application::configure()
        .replace_env(Env::from_iter([
            ("APP_ENV", "testing"),
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ),
            ("APP_URL", "http://localhost"),
            ("SESSION_DRIVER", "memory"),
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", "sqlite::memory:"),
            ("LGPD_TAKEDOWN_ROUTE", "lgpd/takedown"),
        ]))
        .with_providers(|providers| {
            providers.add(LgpdTakedownServiceProvider::<User>::new().reportable(
                "post",
                Reportable::new("posts", "taken_down_at").author("user_id"),
            ));
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .refresh_database()
        .create()
}

async fn posts() -> laravel::Result<()> {
    db::default_connection()?
        .schema()
        .create("posts", |table| {
            table.id();
            table.big_integer("user_id");
            table.timestamp("taken_down_at").nullable();
        })
        .await?;
    for user in [7_i64, 8] {
        db::table("posts").insert(values! { user_id: user }).await?;
    }
    Ok(())
}

async fn hidden(id: i64) -> laravel::Result<bool> {
    Ok(db::table("posts")
        .filter(col("id").eq(id))
        .value::<Timestamp>("taken_down_at")
        .await?
        .is_some())
}

fn notice(id: i64, category: ReportCategory) -> Notice {
    Notice {
        content: Subject::new("post", id),
        name: "Ana".into(),
        email: " Ana@Example.com ".into(),
        role: ReporterRole::Representative,
        category,
        description: None,
        reporter: None,
    }
}

#[tokio::test]
async fn notices_removal_appeal_and_authority_reports() {
    app()
        .scope(async || {
            posts().await?;

            let anonymous = Notice {
                name: " ".into(),
                ..notice(1, ReportCategory::Bullying)
            };
            assert!(
                report(anonymous).await.is_err(),
                "reporter must be identified"
            );
            assert!(
                report(notice(99, ReportCategory::Bullying)).await.is_err(),
                "missing content"
            );

            let mut grave = report(notice(1, ReportCategory::Grooming)).await?;
            assert_eq!(grave.status, "removed", "grave content goes down at once");
            assert!(grave.automated);
            assert_eq!(grave.reporter_email, "ana@example.com");
            assert!(hidden(1).await?);
            assert_eq!(author(&grave).await?.as_deref(), Some("7"));
            assert_eq!(owing_authority_report().await?.len(), 1);
            reported_to_authority(&mut grave, Some("SaferNet-1")).await?;
            assert!(owing_authority_report().await?.is_empty());

            appeal(&mut grave, "It was a family photo").await?;
            assert!(appeal(&mut grave, "again").await.is_err());
            assert_eq!(awaiting_appeal_decision().await?.len(), 1);
            decide_appeal(&mut grave, true, "Restored after review").await?;
            assert!(!hidden(1).await?);
            assert!(grave.restored_at.is_some());

            let mut bullying = report(notice(2, ReportCategory::Bullying)).await?;
            assert_eq!(bullying.status, "open");
            assert!(!hidden(2).await?);
            reject(&mut bullying, "Not bullying", false).await?;
            assert!(
                remove(&mut bullying, "x", false).await.is_err(),
                "already decided"
            );
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn flags_abusive_reporters() {
    app()
        .scope(async || {
            posts().await?;
            for _ in 0..5 {
                let mut r = report(notice(2, ReportCategory::Other)).await?;
                reject(&mut r, "Unfounded", false).await?;
            }
            assert!(is_abusive_reporter("ana@example.com").await?);
            assert!(
                report(notice(2, ReportCategory::Other))
                    .await?
                    .reporter_flagged
            );
            Ok::<(), laravel::Error>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn public_notice_endpoint() {
    let app = app();
    app.scope(posts).await.unwrap();
    let created = app
        .post("/lgpd/takedown")
        .header("content-type", "application/json")
        .body(
            json!({ "type": "post", "id": 2, "name": "Ana", "email": "ana@example.com",
                    "role": "victim", "category": "self_harm" })
            .to_string(),
        )
        .await;
    created.assert_status(201);
    let body: Value = serde_json::from_str(&created.text()).unwrap();
    assert_eq!(body["status"], "open");

    app.post("/lgpd/takedown")
        .header("content-type", "application/json")
        .body(
            json!({ "type": "comment", "id": 1, "name": "Ana", "email": "ana@example.com",
                      "role": "victim", "category": "other" })
            .to_string(),
        )
        .await
        .assert_status(404);
    app.post("/lgpd/takedown")
        .header("content-type", "application/json")
        .body(
            json!({ "type": "post", "id": 1, "name": "Ana", "email": "ana@example.com",
                      "role": "nobody", "category": "other" })
            .to_string(),
        )
        .await
        .assert_status(422);

    app.scope(async || {
        assert_eq!(ContentReport::query().count().await?, 1);
        Ok::<(), laravel::Error>(())
    })
    .await
    .unwrap();
}
