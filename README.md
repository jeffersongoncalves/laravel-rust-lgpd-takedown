![Laravel Rust LGPD Takedown](banners/laravel-rust-lgpd-takedown.png)

# Laravel Rust LGPD Takedown

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-lgpd-takedown?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-lgpd-takedown/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-lgpd-takedown/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-lgpd-takedown/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-lgpd-takedown?style=flat-square)](LICENSE.md)

Notice and takedown for children and adolescents (ECA Digital, Lei 15.211/2025, arts. 27 to 30, and Decreto 12.880/2026) for [Laravel for Rust](https://laravel.com/rust):

- **Identified notices** (art. 29, § 2): name and a valid email, through code or a public endpoint (arts. 28 and 29, § 3).
- **Grave content goes down at once**: apparent sexual exploitation, sexual abuse, kidnapping or grooming (art. 27). It is flagged until reported to the authorities.
- **Removed content is hidden, not deleted**: kept as evidence for the retention period (Marco Civil, art. 27, §§ 2 and 3).
- **Author appeal** (art. 30) within 30 days; a successful appeal restores the content.
- **Abusive reporters**: 5 rejected notices within 30 days flag the next ones.

Rust port of [jeffersongoncalves/laravel-lgpd-takedown](https://github.com/jeffersongoncalves/laravel-lgpd-takedown).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.
>
> This crate gives you tooling. It does not make you compliant on its own.

## Installation

```toml
[dependencies]
laravel-rust-lgpd-takedown = { git = "https://github.com/jeffersongoncalves/laravel-rust-lgpd-takedown" }
laravel-rust-privacy = { git = "https://github.com/jeffersongoncalves/laravel-rust-privacy" }
```

Reportable content is declared by table: taking it down sets a nullable timestamp column (hide rows where it is set), restoring clears it.

```rust
use laravel_rust_lgpd_takedown::{LgpdTakedownServiceProvider, Reportable};

providers.add(LgpdTakedownServiceProvider::<User>::new().reportable(
    "post",
    Reportable::new("posts", "taken_down_at").author("user_id"), // .key("uuid") for another key
));
```

The provider adds the `lgpd_content_reports` migration, `lgpd:takedown`, `lgpd:takedown-prune` and a daily prune.

| Env | Default | |
|---|---|---|
| `LGPD_TAKEDOWN_ROUTE` | unset | Path of the public `POST` notice endpoint (web group); unset = no endpoint |
| `LGPD_TAKEDOWN_REMOVE_GRAVE_IMMEDIATELY` | `true` | Take grave content down when reported |

Retention (6 months), the appeal window (30 days) and the abuse threshold (5 within 30 days) live in `TakedownConfig`; change them with `config.section_mut::<TakedownConfig>()`.

## Usage

```rust
use laravel_rust_lgpd_takedown::{self as takedown, Notice, ReportCategory, ReporterRole};
use laravel_rust_privacy::Subject;

let mut notice = takedown::report(Notice {
    content: Subject::new("post", post.id),
    name: "Ana".into(),
    email: "ana@example.com".into(),
    role: ReporterRole::Representative,
    category: ReportCategory::Bullying,
    description: None,
    reporter: None,
}).await?;

takedown::remove(&mut notice, "Bullying a minor", false).await?;    // or reject(..)
takedown::author(&notice).await?;                                    // Some("7"): tell them (art. 30)
takedown::author_notified(&mut notice).await?;
takedown::appeal(&mut notice, "It was a joke between friends").await?;
takedown::decide_appeal(&mut notice, true, "Restored").await?;       // true puts the content back

takedown::reported_to_authority(&mut grave, Some("protocol")).await?;
takedown::owing_authority_report().await?;
takedown::awaiting_appeal_decision().await?;
```

The endpoint takes `{"type": "post", "id": 2, "name", "email", "role", "category", "description"?}` and answers `201 {"id", "status"}`. Roles: `victim`, `representative`, `public_prosecutor`, `entity`, `user`. Categories: `sexual_exploitation`, `sexual_abuse`, `kidnapping`, `grooming`, `violence`, `self_harm`, `bullying`, `gambling`, `predatory_advertising`, `other`.

```bash
your-app lgpd:takedown --json     # open, authority_report_pending, appeals
your-app lgpd:takedown-prune      # notices past retention, unless an appeal is pending
```

## Errors

Every function returns `laravel::Result`: an unidentified reporter is a `422`, an unknown content type or missing content a `404`, deciding a decided notice or appealing outside the rules an error. Differences from the PHP package: content is declared by table and hidden column instead of a `ReportableContent` contract, and there are no events (read `author()` and the lists).

## Testing

```bash
cargo test
```

On Windows, run the database tests in Docker (`rust:1`); SQLite paths on `D:\` trip the test database.

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
