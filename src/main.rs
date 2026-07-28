use std::fmt::Write as _;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode as ProcessExitCode;

use beget::api::BegetClient;
use beget::credentials;
use beget::error::{JsonEnvelope, JsonError};
use beget::model::{Record, RecordType, ZoneFile};
use beget::{AppError, ExitCode};
use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use secrecy::SecretString;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Parser)]
#[command(name = "beget", version, about = "Unofficial CLI for Beget services")]
#[command(after_help = "Unofficial project; not affiliated with or endorsed by Beget LLC.")]
struct Cli {
    #[arg(long, value_enum, default_value = "human", global = true)]
    output: Output,
    #[arg(long, global = true)]
    non_interactive: bool,
    #[arg(long, global = true)]
    show_sensitive: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq)]
enum Output {
    Human,
    Json,
}

#[derive(Subcommand)]
enum Command {
    Auth {
        #[command(subcommand)]
        command: AuthCommand,
    },
    Dns {
        #[command(subcommand)]
        command: DnsCommand,
    },
    Completions {
        shell: Shell,
    },
    SelfUpdate {
        #[arg(long)]
        check: bool,
    },
}

#[derive(Subcommand)]
enum AuthCommand {
    Login,
    Status,
    Logout,
}

#[derive(Subcommand)]
enum DnsCommand {
    Domain {
        #[command(subcommand)]
        command: DomainCommand,
    },
    Zone {
        #[command(subcommand)]
        command: ZoneCommand,
    },
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
}

#[derive(Subcommand)]
enum DomainCommand {
    List,
}

#[derive(Subcommand)]
enum ZoneCommand {
    Show {
        zone: String,
    },
    Export {
        zone: String,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        force: bool,
    },
    Apply {
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        allow_unmanaged_delete: bool,
    },
}

#[derive(Args, Clone)]
struct Selector {
    zone: String,
    #[arg(long)]
    name: String,
    #[arg(long, value_enum)]
    r#type: CliRecordType,
    #[arg(long)]
    value: String,
    #[arg(long)]
    priority: Option<u16>,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliRecordType {
    A,
    Mx,
    Txt,
    Cname,
    Ns,
}

impl From<CliRecordType> for RecordType {
    fn from(value: CliRecordType) -> Self {
        match value {
            CliRecordType::A => Self::A,
            CliRecordType::Mx => Self::MX,
            CliRecordType::Txt => Self::TXT,
            CliRecordType::Cname => Self::CNAME,
            CliRecordType::Ns => Self::NS,
        }
    }
}

#[derive(Subcommand)]
enum RecordCommand {
    List {
        zone: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, value_enum)]
        r#type: Option<CliRecordType>,
    },
    Get(Selector),
    Add(Selector),
    Update {
        #[command(flatten)]
        old: Selector,
        #[arg(long)]
        new_value: String,
        #[arg(long)]
        new_priority: Option<u16>,
    },
    Delete(Selector),
}

#[tokio::main]
async fn main() -> ProcessExitCode {
    let cli = Cli::parse();
    match run(&cli).await {
        Ok(value) => {
            emit_success(cli.output, value, cli.show_sensitive);
            ProcessExitCode::from(ExitCode::Success as u8)
        }
        Err(error) => {
            emit_error(cli.output, &error);
            ProcessExitCode::from(error.exit_code() as u8)
        }
    }
}

async fn run(cli: &Cli) -> Result<serde_json::Value, AppError> {
    match &cli.command {
        Command::Completions { shell } => {
            clap_complete::generate(*shell, &mut Cli::command(), "beget", &mut io::stdout());
            return Ok(serde_json::json!({ "generated": true }));
        }
        Command::Auth { command } => return run_auth(command, cli.non_interactive),
        Command::SelfUpdate { check } => {
            return serde_json::to_value(beget::update::update(*check).await?)
                .map_err(|e| AppError::Internal(e.into()));
        }
        Command::Dns { .. } => {}
    }
    let client = BegetClient::new(credentials::load()?)?;
    match &cli.command {
        Command::Dns { command } => run_dns(client, command, cli).await,
        _ => unreachable!(),
    }
}

fn run_auth(command: &AuthCommand, non_interactive: bool) -> Result<serde_json::Value, AppError> {
    match command {
        AuthCommand::Login => {
            if non_interactive {
                return Err(AppError::Credentials(
                    "auth login is interactive; use BEGET_LOGIN and BEGET_API_PASSWORD in CI"
                        .into(),
                ));
            }
            eprint!("Beget login: ");
            io::stderr()
                .flush()
                .map_err(|e| AppError::Internal(e.into()))?;
            let mut login = String::new();
            io::stdin()
                .read_line(&mut login)
                .map_err(|e| AppError::Internal(e.into()))?;
            let login = login.trim();
            if login.is_empty() {
                return Err(AppError::Validation("login must not be empty".into()));
            }
            let password = rpassword::prompt_password("Beget API password: ")
                .map_err(|e| AppError::Credentials(e.to_string()))?;
            credentials::save(login, &SecretString::from(password))?;
            Ok(serde_json::json!({ "login": login }))
        }
        AuthCommand::Status => {
            let credentials = credentials::load()?;
            Ok(serde_json::json!({ "configured": true, "login": credentials.login }))
        }
        AuthCommand::Logout => {
            credentials::remove()?;
            Ok(serde_json::json!({ "removed": true }))
        }
    }
}

async fn run_dns(
    client: BegetClient,
    command: &DnsCommand,
    cli: &Cli,
) -> Result<serde_json::Value, AppError> {
    match command {
        DnsCommand::Domain {
            command: DomainCommand::List,
        } => Ok(serde_json::to_value(client.domains().await?)
            .map_err(|e| AppError::Internal(e.into()))?),
        DnsCommand::Zone { command } => run_zone(&client, command, cli).await,
        DnsCommand::Record { command } => run_record(&client, command).await,
    }
}

async fn fetch_zone(client: &BegetClient, zone: &str) -> Result<ZoneFile, AppError> {
    let zone = beget::model::normalize_domain(zone)?;
    let domains = client.domains().await?;
    let domain = domains
        .iter()
        .find(|domain| {
            domain
                .fqdn
                .trim_end_matches('.')
                .eq_ignore_ascii_case(&zone)
        })
        .ok_or_else(|| AppError::Validation(format!("domain is not in the account: {zone}")))?;
    let mut names = vec![("@".to_owned(), zone.clone())];
    for subdomain in client
        .subdomains()
        .await?
        .into_iter()
        .filter(|subdomain| subdomain.domain_id == domain.id)
    {
        if let Some(relative) = subdomain.fqdn.strip_suffix(&format!(".{zone}")) {
            names.push((relative.to_owned(), subdomain.fqdn));
        }
    }
    let mut records = Vec::new();
    for (name, fqdn) in names {
        let data = client.dns_data(&fqdn).await?;
        for (kind, values) in data.records {
            let record_type = match kind.as_str() {
                "A" => Some(RecordType::A),
                "MX" => Some(RecordType::MX),
                "TXT" => Some(RecordType::TXT),
                "CNAME" => Some(RecordType::CNAME),
                "NS" => Some(RecordType::NS),
                _ => None,
            };
            if let Some(record_type) = record_type {
                for api_record in values {
                    if let Some(value) = api_record.value {
                        records.push(Record {
                            name: name.clone(),
                            record_type,
                            value,
                            priority: Some(api_record.priority),
                        });
                    }
                }
            }
        }
    }
    ZoneFile {
        schema: Some(
            "https://raw.githubusercontent.com/psimonov/beget/main/schema/zone.schema.json".into(),
        ),
        schema_version: 1,
        zone,
        records,
    }
    .normalize_and_validate()
}

async fn run_zone(
    client: &BegetClient,
    command: &ZoneCommand,
    cli: &Cli,
) -> Result<serde_json::Value, AppError> {
    match command {
        ZoneCommand::Show { zone } => serde_json::to_value(fetch_zone(client, zone).await?)
            .map_err(|e| AppError::Internal(e.into())),
        ZoneCommand::Export { zone, file, force } => {
            if file.exists() && !force {
                return Err(AppError::Validation(format!(
                    "{} already exists; use --force to overwrite",
                    file.display()
                )));
            }
            let zone = fetch_zone(client, zone).await?;
            fs::write(
                file,
                serde_json::to_vec_pretty(&zone).map_err(|e| AppError::Internal(e.into()))?,
            )
            .map_err(|e| AppError::Internal(e.into()))?;
            Ok(serde_json::json!({ "file": file, "records": zone.records.len() }))
        }
        ZoneCommand::Apply {
            file,
            dry_run,
            yes,
            force: _,
            allow_unmanaged_delete,
        } => {
            let desired: ZoneFile = serde_json::from_slice(
                &fs::read(file).map_err(|e| AppError::Validation(e.to_string()))?,
            )
            .map_err(|e| AppError::Validation(format!("invalid zone JSON: {e}")))?;
            let desired = desired.normalize_and_validate()?;
            let current = fetch_zone(client, &desired.zone).await?;
            if current.records == desired.records {
                return Ok(serde_json::json!({ "changed": false, "diff": [] }));
            }
            let current_names: std::collections::BTreeSet<_> =
                current.records.iter().map(|r| r.name.clone()).collect();
            let desired_names: std::collections::BTreeSet<_> =
                desired.records.iter().map(|r| r.name.clone()).collect();
            let deleted: Vec<_> = current_names.difference(&desired_names).cloned().collect();
            let state = beget::state::load(client.account(), &desired.zone)?;
            let unmanaged: Vec<_> = deleted
                .iter()
                .filter(|name| !state.managed_subdomains.contains(*name))
                .cloned()
                .collect();
            if !unmanaged.is_empty() && !allow_unmanaged_delete {
                return Err(AppError::Confirmation(format!(
                    "zone removes unmanaged subdomains {unmanaged:?}; use --allow-unmanaged-delete --yes"
                )));
            }
            if *dry_run {
                return Ok(serde_json::json!({
                    "changed": true,
                    "beforeRecords": current.records.len(),
                    "afterRecords": desired.records.len()
                }));
            }
            if !yes {
                if cli.non_interactive || !io::stdin().is_terminal() {
                    return Err(AppError::Confirmation(
                        "zone apply requires --yes in non-interactive mode".into(),
                    ));
                }
                eprint!("Apply zone changes to {}? [y/N] ", desired.zone);
                io::stderr()
                    .flush()
                    .map_err(|e| AppError::Internal(e.into()))?;
                let mut answer = String::new();
                io::stdin()
                    .read_line(&mut answer)
                    .map_err(|e| AppError::Internal(e.into()))?;
                if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                    return Err(AppError::Confirmation("operation cancelled".into()));
                }
            }
            apply_zone(client, &current, &desired, &true).await?;
            let mut managed = state.managed_subdomains;
            managed.extend(
                desired_names
                    .difference(&current_names)
                    .filter(|name| name.as_str() != "@")
                    .cloned(),
            );
            for name in deleted {
                managed.remove(&name);
            }
            beget::state::save(
                client.account(),
                &desired.zone,
                &beget::state::ZoneState {
                    schema_version: 1,
                    managed_subdomains: managed,
                },
            )?;
            Ok(serde_json::json!({ "changed": true, "records": desired.records.len() }))
        }
    }
}

async fn apply_zone(
    client: &BegetClient,
    current: &ZoneFile,
    desired: &ZoneFile,
    allow_delete: &bool,
) -> Result<(), AppError> {
    let domains = client.domains().await?;
    let domain = domains
        .iter()
        .find(|d| d.fqdn.eq_ignore_ascii_case(&desired.zone))
        .ok_or_else(|| AppError::Validation("root domain not found".into()))?;
    let mut subdomains = client.subdomains().await?;
    let desired_groups = desired.grouped();
    for (name, records) in &desired_groups {
        let fqdn = if name == "@" {
            desired.zone.clone()
        } else {
            format!("{name}.{}", desired.zone)
        };
        if name != "@"
            && !subdomains
                .iter()
                .any(|s| s.fqdn.eq_ignore_ascii_case(&fqdn))
        {
            let id = client.add_subdomain(name, &domain.id).await?;
            subdomains.push(beget::api::Subdomain {
                id,
                fqdn: fqdn.clone(),
                domain_id: domain.id.clone(),
            });
        }
        client.change_records(&fqdn, records).await?;
    }
    if *allow_delete {
        for subdomain in subdomains {
            let suffix = format!(".{}", desired.zone);
            if let Some(name) = subdomain.fqdn.strip_suffix(&suffix)
                && !desired_groups.contains_key(name)
            {
                client.delete_subdomain(&subdomain.id).await?;
            }
        }
    }
    let actual = fetch_zone(client, &desired.zone).await?;
    if actual.records != desired.records {
        // Best-effort compensation for records that still exist.
        for (name, records) in current.grouped() {
            let fqdn = if name == "@" {
                current.zone.clone()
            } else {
                format!("{name}.{}", current.zone)
            };
            let _ = client.change_records(&fqdn, &records).await;
        }
        return Err(AppError::Conflict(
            "Beget state did not match the requested zone; rollback was attempted".into(),
        ));
    }
    Ok(())
}

async fn run_record(
    client: &BegetClient,
    command: &RecordCommand,
) -> Result<serde_json::Value, AppError> {
    match command {
        RecordCommand::List { zone, name, r#type } => {
            let mut zone = fetch_zone(client, zone).await?;
            zone.records.retain(|record| {
                name.as_ref().is_none_or(|name| &record.name == name)
                    && r#type.is_none_or(|kind| record.record_type == kind.into())
            });
            serde_json::to_value(zone.records).map_err(|e| AppError::Internal(e.into()))
        }
        RecordCommand::Get(selector) => {
            let record = selector_record(selector);
            let zone = fetch_zone(client, &selector.zone).await?;
            let found = zone
                .records
                .into_iter()
                .find(|candidate| candidate == &record)
                .ok_or_else(|| AppError::Validation("record not found".into()))?;
            serde_json::to_value(found).map_err(|e| AppError::Internal(e.into()))
        }
        RecordCommand::Add(selector) => mutate_record(client, selector, None, Mutation::Add).await,
        RecordCommand::Delete(selector) => {
            mutate_record(client, selector, None, Mutation::Delete).await
        }
        RecordCommand::Update {
            old,
            new_value,
            new_priority,
        } => {
            let mut new = selector_record(old);
            new.value.clone_from(new_value);
            if new_priority.is_some() {
                new.priority = *new_priority;
            }
            mutate_record(client, old, Some(new), Mutation::Update).await
        }
    }
}

#[derive(Clone, Copy)]
enum Mutation {
    Add,
    Update,
    Delete,
}

fn selector_record(selector: &Selector) -> Record {
    Record {
        name: selector.name.clone(),
        record_type: selector.r#type.into(),
        value: selector.value.clone(),
        priority: selector.priority,
    }
}

async fn mutate_record(
    client: &BegetClient,
    selector: &Selector,
    replacement: Option<Record>,
    mutation: Mutation,
) -> Result<serde_json::Value, AppError> {
    let mut zone = fetch_zone(client, &selector.zone).await?;
    let old = selector_record(selector);
    match mutation {
        Mutation::Add => {
            if zone.records.contains(&old) {
                return Err(AppError::Validation("record already exists".into()));
            }
            zone.records.push(old);
        }
        Mutation::Update | Mutation::Delete => {
            let index = zone
                .records
                .iter()
                .position(|record| record == &old)
                .ok_or_else(|| AppError::Validation("record not found".into()))?;
            if let Some(replacement) = replacement {
                zone.records[index] = replacement;
            } else {
                zone.records.remove(index);
            }
        }
    }
    let desired = zone.normalize_and_validate()?;
    apply_zone(
        client,
        &fetch_zone(client, &desired.zone).await?,
        &desired,
        &matches!(mutation, Mutation::Delete),
    )
    .await?;
    Ok(serde_json::json!({ "changed": true }))
}

fn emit_success<T: Serialize>(output: Output, data: T, show_sensitive: bool) {
    let mut value = serde_json::to_value(data).expect("serializable response");
    if !show_sensitive {
        redact_txt(&mut value);
    }
    if output == Output::Json {
        println!(
            "{}",
            serde_json::to_string_pretty(&JsonEnvelope {
                schema_version: 1,
                status: "success",
                changed: true,
                data: Some(value),
                error: None,
            })
            .expect("serializable response")
        );
    } else {
        println!(
            "{}",
            serde_json::to_string_pretty(&value).expect("serializable response")
        );
    }
}

fn redact_txt(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items {
                redact_txt(item);
            }
        }
        serde_json::Value::Object(object) => {
            let is_txt = object
                .get("type")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|kind| kind == "TXT");
            if is_txt && let Some(serde_json::Value::String(secret)) = object.get_mut("value") {
                let fingerprint = Sha256::digest(secret.as_bytes());
                let short =
                    fingerprint[..4]
                        .iter()
                        .fold(String::with_capacity(8), |mut output, byte| {
                            write!(output, "{byte:02x}").expect("writing to String cannot fail");
                            output
                        });
                *secret = format!("<redacted:sha256:{short}>");
            }
            for child in object.values_mut() {
                redact_txt(child);
            }
        }
        _ => {}
    }
}

fn emit_error(output: Output, error: &AppError) {
    if output == Output::Json {
        eprintln!(
            "{}",
            serde_json::to_string_pretty(&JsonEnvelope::<serde_json::Value> {
                schema_version: 1,
                status: "error",
                changed: false,
                data: None,
                error: Some(JsonError {
                    code: error.stable_code(),
                    message: error.to_string(),
                }),
            })
            .expect("serializable error")
        );
    } else {
        eprintln!("error: {error}");
    }
}
